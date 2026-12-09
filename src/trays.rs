// Written by art/tree.mjs.
use crate::Tray;

/// The drawing's view box.
pub const VIEW: (f64, f64) = (820.0, 670.0);
/// Orbit radii as shares of a tray's radius.
pub const ORBITS: [f64; 4] = [0.28, 0.49, 0.7, 0.91];
/// Screen centre and radius of each tray: six ranked repositories, then the crown.
pub const TRAYS: [Tray; 7] = [
    Tray { x: 148.0, y: 200.6, r: 128.0 },
    Tray { x: 672.0, y: 221.3, r: 120.0 },
    Tray { x: 138.0, y: 379.0, r: 112.0 },
    Tray { x: 682.0, y: 389.4, r: 106.0 },
    Tray { x: 178.0, y: 534.8, r: 84.0 },
    Tray { x: 638.0, y: 540.0, r: 84.0 },
    Tray { x: 410.0, y: 107.0, r: 118.0 },
];
