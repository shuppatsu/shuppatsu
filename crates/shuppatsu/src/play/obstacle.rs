//! The obstacle scene's 3D view (draw callback 0x41b260, docs/re/scene.md §10): the
//! level-crossing set at the origin, the obstacle being shoved and its debris, and the player's
//! train replaying its approach, on black with the scene's camera at 40°.

use super::Play;
use glam::{Mat4, Vec3};
use shuppatsu_engine::drive::Drive;
use shuppatsu_engine::obstacle_scene::{
    Debris, Obstacle, ObstacleSceneSim, PART_DEBRIS, PART_OBSTACLE, PART_SET,
};
use shuppatsu_formats::result_camera::ResultTables;
use shuppatsu_formats::traffic::TrainModels;
use shuppatsu_render::effects::EffectGeometry;
use shuppatsu_render::{Camera, FrameGeometry, PartLibrary};

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> Vec3 {
    Vec3::from(a).lerp(Vec3::from(b), t)
}

/// The obstacle's model matrix: translate, then 0x418080 (yaw), 0x418100 (roll) and 0x418000
/// (pitch, always 0), applied to the local frame in that order (scene.md §1 conventions).
fn obstacle_matrix(o: &Obstacle, prev: &Obstacle, t: f32) -> Mat4 {
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    Mat4::from_translation(lerp3(prev.pos, o.pos, t))
        * Mat4::from_rotation_y(lerp(prev.yaw, o.yaw))
        * Mat4::from_rotation_z(lerp(prev.roll, o.roll))
}

impl Play {
    /// The scene's frame, if the rules show it this tick; returns its camera.
    pub(super) fn obstacle_compose(
        drive: &Drive,
        tables: &ResultTables,
        models: &TrainModels,
        library: &PartLibrary,
        frame: &mut FrameGeometry,
        fx: &mut EffectGeometry,
        alpha: f32,
    ) -> Option<Camera> {
        let sim: &ObstacleSceneSim = drive.rules().obstacle_view()?;
        let t = alpha.clamp(0.0, 1.0);
        frame.clear(library);
        fx.clear();
        let (eye0, target0, obstacle0, debris0) = match sim.prev.as_deref() {
            Some(p) => (p.eye, p.target, p.obstacle, p.debris),
            None => (sim.eye, sim.target, sim.obstacle, sim.debris),
        };
        frame.add_instance(library, PART_SET, &Mat4::IDENTITY);

        // Loose debris at its own position; the rest rides on the obstacle.
        let loose =
            |k: usize, d: &Debris| (k < sim.released).then(|| lerp3(debris0[k].pos, d.pos, t));
        for (k, d) in sim.debris.iter().enumerate() {
            if let Some(p) = loose(k, d) {
                frame.add_instance(library, PART_DEBRIS, &Mat4::from_translation(p));
            }
        }
        let m = obstacle_matrix(&sim.obstacle, &obstacle0, t);
        frame.add_instance(library, PART_OBSTACLE, &m);
        for d in sim.debris.iter().skip(sim.released) {
            let local = Mat4::from_translation(Vec3::from(d.offset));
            frame.add_instance(library, PART_DEBRIS, &(m * local));
        }

        // The player's train: the stage's direction-1 car list (`0x45735c[0x4596e0[stage]·3]`)
        // from `dist × −0.1 − 0x4696cc[train type] + 2.3`, each car at its spacing, LOD 0
        // (0x432120 draws the record's first part).
        let stage = drive.rules().stage().0;
        let row = tables.stage_rows.get(stage).copied().unwrap_or(-1);
        let cars = usize::try_from(row)
            .ok()
            .and_then(|r| models.row(r))
            .map(|m| m.cars[1].as_slice())
            .unwrap_or_default();
        let dist = sim.prev_dist + (sim.dist - sim.prev_dist) * t;
        let offset = tables.train_offset(drive.train().train_type);
        let mut z = sim.train_z(dist, offset);
        for car in cars {
            z += car.spacing;
            if car.lods[0] != 0 {
                frame.add_instance(
                    library,
                    car.lods[0],
                    &Mat4::from_translation(Vec3::new(0.0, 0.0, z)),
                );
            }
        }
        Some(Camera {
            eye: lerp3(eye0, sim.eye, t),
            target: lerp3(target0, sim.target, t),
        })
    }
}
