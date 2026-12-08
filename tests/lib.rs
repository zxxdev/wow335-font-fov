#![allow(dead_code)]

#[path = "../src/atlas.rs"]
mod atlas;
#[path = "../src/batch.rs"]
mod batch;
#[path = "../src/coverage.rs"]
mod coverage;
#[path = "../src/fov.rs"]
mod fov;
#[path = "../src/glyph.rs"]
mod glyph;
#[path = "../src/logfile.rs"]
mod logfile;
#[path = "../src/pick.rs"]
mod pick;
#[path = "../src/portrait.rs"]
mod portrait;
#[path = "../src/ports.rs"]
mod ports;
#[path = "../src/ps.rs"]
mod ps;
#[path = "../src/record.rs"]
mod record;
#[path = "../src/union.rs"]
mod union;

#[cfg(test)]
mod reference;
#[cfg(test)]
mod shapes;

#[cfg(test)]
mod atlas_tests;
#[cfg(test)]
#[path = "batch.rs"]
mod batch_tests;
#[cfg(test)]
#[path = "fov.rs"]
mod fov_tests;
#[cfg(test)]
#[path = "logfile.rs"]
mod logfile_tests;
#[cfg(test)]
mod nonzero;
#[cfg(test)]
#[path = "pick.rs"]
mod pick_tests;
#[cfg(test)]
#[path = "portrait.rs"]
mod portrait_tests;
#[cfg(test)]
#[path = "ports.rs"]
mod ports_tests;
#[cfg(test)]
#[path = "ps.rs"]
mod ps_tests;
#[cfg(test)]
mod records;
