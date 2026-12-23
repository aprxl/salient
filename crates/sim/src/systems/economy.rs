//! Gold, storage, population and replenishment (design section 3), and the
//! baseline bookkeeping of the commitment slider (section 4).

use crate::balance::*;
use crate::state::World;

pub(crate) fn update(world: &mut World) {
    let tick = world.tick;
    for nation in world.nations.iter_mut().filter(|n| n.alive) {
        let max = nation.max_troops();
        if nation.troops > max {
            nation.troops -= ((nation.troops - max) * OVERFLOW_DRAIN * DT).max(DT);
            nation.troops = nation.troops.max(max);
        } else {
            let fill = nation.troops / max;
            let rate = REPLENISH_SLOW + REPLENISH_PEAK * 4.0 * fill * (1.0 - fill);
            // Hospitals and bases speed recovery; they do nothing under fire.
            let care = match nation.baseline {
                Some(_) => WAR_REPLENISH,
                None => {
                    let care = 1.0 + nation.bonuses.replenish;
                    nation.weariness = (nation.weariness - care * DT / WEARINESS_SECONDS).max(0.0);
                    care * (1.0 - WEARINESS_SLOW * nation.weariness)
                }
            };
            let gain = max * rate * care * DT;
            nation.troops = (nation.troops + gain).min(max);
        }
        nation.gold = (nation.gold + nation.income() * f64::from(DT)).min(nation.storage());
        if let Some(baseline) = nation.baseline {
            nation.baseline = if tick - nation.last_fight >= BASELINE_CLEAR_TICKS {
                None
            } else {
                Some(baseline.max(nation.troops))
            };
        }
    }
}
