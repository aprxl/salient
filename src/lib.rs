//! The Salient app: camera, world renderer, window, UI and headless tools.
//! Game simulation belongs in the GPU-free `salient-sim` crate.

pub mod app;
mod bench;
pub mod camera;
pub mod capture;
pub mod cli;
pub mod demo;
pub mod game;
mod headless;
pub mod render;
pub mod scenario;
mod script;
pub mod settings;
pub mod shell;
pub mod sound;
pub mod ui;
