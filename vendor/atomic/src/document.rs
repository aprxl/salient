use crate::{
    model::{Model, ModelRef},
    scene::{Kind, Material, Object, Scene, Vec3},
};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

const MAX_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone)]
struct Change {
    index: usize,
    before: Option<Object>,
    after: Option<Object>,
    previous: u64,
    next: u64,
}

pub struct Document {
    scene: Scene,
    path: PathBuf,
    source: Vec<u8>,
    undo: Vec<Change>,
    redo: Vec<Change>,
    current: u64,
    saved: u64,
    serial: u64,
}

pub fn encode(scene: &Scene) -> Result<Vec<u8>, String> {
    scene.validate()?;
    // One record per line keeps object edits local in diffs.
    let mut bytes = format!(
        "{{\n  \"version\": {},\n  \"name\": {},\n  \"camera\": {},\n  \"objects\": [\n",
        scene.version,
        serde_json::json!(scene.name),
        serde_json::to_string(&scene.camera).map_err(|e| e.to_string())?
    )
    .into_bytes();
    for (i, object) in scene.objects.iter().enumerate() {
        if i != 0 {
            bytes.extend_from_slice(b",\n");
        }
        bytes.extend_from_slice(b"    ");
        serde_json::to_writer(&mut bytes, object).map_err(|e| e.to_string())?;
    }
    bytes.extend_from_slice(b"\n  ]\n}\n");
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Scene exceeds 32 MiB".into());
    }
    Ok(bytes)
}

impl Document {
    pub fn load(path: &Path) -> Result<Self, String> {
        let path = path
            .canonicalize()
            .map_err(|e| format!("{} • {e}", path.display()))?;
        let file = fs::File::open(&path).map_err(|e| e.to_string())?;
        let mut source = Vec::new();
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut source)
            .map_err(|e| e.to_string())?;
        if source.len() as u64 > MAX_BYTES {
            return Err("Scene exceeds 32 MiB".into());
        }
        let mut scene: Scene = serde_json::from_slice(&source).map_err(|e| e.to_string())?;
        scene.validate()?;
        let mut assets: HashMap<String, Arc<Model>> = HashMap::new();
        let root = path.parent().ok_or("Missing scene directory")?;
        for object in &mut scene.objects {
            let Some(link) = &mut object.model else {
                continue;
            };
            if !assets.contains_key(&link.file) {
                let file = root
                    .join(&link.file)
                    .canonicalize()
                    .map_err(|e| format!("{} • {e}", link.file))?;
                if !file.starts_with(root) {
                    return Err("Model must be inside the scene directory".into());
                }
                let asset = Model::parse(&Model::read(&file)?)
                    .map_err(|e| format!("{} • {e}", link.file))?;
                assets.insert(link.file.clone(), Arc::new(asset));
            }
            link.asset = assets.get(&link.file).cloned();
            link.validate()?;
        }
        Ok(Self {
            scene,
            path,
            source,
            undo: vec![],
            redo: vec![],
            current: 0,
            saved: 0,
            serial: 0,
        })
    }
    pub fn scene(&self) -> &Scene {
        &self.scene
    }
    pub fn dirty(&self) -> bool {
        self.current != self.saved
    }
    pub fn revision(&self) -> u64 {
        self.current
    }
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn save(&mut self) -> Result<(), String> {
        if !self.dirty() {
            return Ok(());
        }
        let bytes = encode(&self.scene)?;
        // Keep the lock on a stable sibling. The scene itself is replaced on save.
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.path.with_added_extension("atomic-lock"))
            .map_err(|e| e.to_string())?;
        lock.try_lock()
            .map_err(|e| format!("Cannot lock scene • {e}"))?;
        let file = fs::File::open(&self.path).map_err(|e| e.to_string())?;
        let mut current = Vec::new();
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut current)
            .map_err(|e| e.to_string())?;
        if current != self.source {
            return Err("File changed on disk. Save cancelled to protect both versions.".into());
        }
        let mut temp = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())
            .map_err(|e| e.to_string())?;
        temp.write_all(&bytes)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        temp.persist(&self.path).map_err(|e| e.to_string())?;
        self.source = bytes;
        self.saved = self.current;
        Ok(())
    }

    fn check_insert(&self, object: &Object) -> Result<(), String> {
        let i = self.scene.objects.len();
        if i >= Scene::MAX_OBJECTS {
            return Err("Object limit reached".into());
        }
        if self.scene.index(&object.id).is_ok() {
            return Err(format!("Duplicate ID {}", object.id));
        }
        if object.first_person() && self.scene.objects.iter().any(Object::first_person) {
            return Err("Switch the current first-person rig to World first".into());
        }
        object.validate()
    }

    pub fn import_glb(
        &mut self,
        path: &Path,
        id: String,
        position: Vec3,
        first_person: bool,
        clip: Option<&str>,
    ) -> Result<usize, String> {
        let file = format!(
            "models/{}",
            path.file_name()
                .and_then(|v| v.to_str())
                .ok_or("Expected a GLB filename")?
        );
        let mut link = ModelRef {
            file,
            clip: 0,
            first_person,
            asset: None,
        };
        link.validate()?;
        let bytes = Model::read(path)?;
        let model = Arc::new(Model::parse(&bytes)?);
        link.clip = match clip {
            Some(name) => model
                .clip(name)
                .ok_or_else(|| format!("Unknown animation {name}"))?,
            None => model.clip("Idle").unwrap_or(0),
        };
        let size = if first_person {
            [1.; 3]
        } else {
            model.size.to_array()
        };
        link.asset = Some(model);
        let object = Object {
            id,
            name: path.file_stem().unwrap().to_string_lossy().into_owned(),
            group: "Models".into(),
            position,
            size,
            rotation: [0.; 3],
            material: Material::Concrete,
            kind: Kind::Model,
            solid: false,
            open: false,
            model: Some(link),
        };
        self.check_insert(&object)?;
        let root = self.path.parent().unwrap();
        let dest = root.join(&object.model.as_ref().unwrap().file);
        let folder = dest.parent().unwrap();
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        if !folder
            .canonicalize()
            .map_err(|e| e.to_string())?
            .starts_with(root)
        {
            return Err("Model directory is outside the scene".into());
        }
        if dest.exists() {
            if !dest
                .canonicalize()
                .map_err(|e| e.to_string())?
                .starts_with(root)
                || Model::read(&dest)? != bytes
            {
                return Err(
                    "A different asset has that filename. Rename the new GLB before importing."
                        .into(),
                );
            }
        } else {
            let mut temp = tempfile::NamedTempFile::new_in(folder).map_err(|e| e.to_string())?;
            temp.write_all(&bytes)
                .and_then(|_| temp.as_file().sync_all())
                .map_err(|e| e.to_string())?;
            temp.persist_noclobber(dest).map_err(|e| e.to_string())?;
        }
        self.insert(object)
    }

    pub fn insert(&mut self, object: Object) -> Result<usize, String> {
        self.check_insert(&object)?;
        let i = self.scene.objects.len();
        self.record(i, None, Some(object));
        Ok(i)
    }

    pub fn edit(&mut self, index: usize, edit: impl FnOnce(&mut Object)) -> Result<(), String> {
        let before = self
            .scene
            .objects
            .get(index)
            .ok_or("Select an object")?
            .clone();
        let mut after = before.clone();
        edit(&mut after);
        if after.id != before.id {
            return Err("Object IDs are immutable".into());
        }
        after.validate()?;
        if after.first_person()
            && !before.first_person()
            && self.scene.objects.iter().any(Object::first_person)
        {
            return Err("Switch the current first-person rig to World first".into());
        }
        if before != after {
            self.record(index, Some(before), Some(after));
        }
        Ok(())
    }
    pub fn remove(&mut self, index: usize) -> Result<(), String> {
        let before = self
            .scene
            .objects
            .get(index)
            .ok_or("Select an object")?
            .clone();
        self.record(index, Some(before), None);
        Ok(())
    }
    fn record(&mut self, index: usize, before: Option<Object>, after: Option<Object>) {
        self.serial += 1;
        let change = Change {
            index,
            before,
            after,
            previous: self.current,
            next: self.serial,
        };
        self.apply(&change, true);
        self.redo.clear();
        self.undo.push(change);
    }
    fn apply(&mut self, change: &Change, forward: bool) -> Option<usize> {
        let (old, new) = if forward {
            (&change.before, &change.after)
        } else {
            (&change.after, &change.before)
        };
        let i = change.index;
        let objects = &mut self.scene.objects;
        match (old, new) {
            (Some(_), Some(object)) => objects[i] = object.clone(),
            (None, Some(object)) => objects.insert(i, object.clone()),
            (Some(_), None) => {
                objects.remove(i);
            }
            (None, None) => unreachable!(),
        }
        self.current = if forward {
            change.next
        } else {
            change.previous
        };
        new.as_ref().map(|_| i)
    }
    pub fn history(&mut self, redo: bool) -> Result<Option<usize>, String> {
        let change = if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        }
        .ok_or("No more edits")?;
        let selected = self.apply(&change, redo);
        if redo {
            self.undo.push(change)
        } else {
            self.redo.push(change)
        }
        Ok(selected)
    }
}
