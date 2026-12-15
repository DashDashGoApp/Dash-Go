//! dashgo-kiosk — Dash-Go 2.0.0 native kiosk (plan rev 7, D19).
//! `render`: display-list painter (tiny-skia + swash + resvg). `x11`: x11rb present/input.
//! `anim`: CSS timing functions + fixed-timestep tween driver (T1), first consumer: A09 message fade.
//! `visual`: T3 gate pixel metrics — per-crop MAD + Sobel edge-map structural violations.
//! `data`: S1 local data client — plain-HTTP GETs from 127.0.0.1 only, typed dashboard payloads.
pub mod anim;
pub mod data;
pub mod input;
pub mod kiosk;
pub mod layout;
pub mod lograte;
pub mod messages;
pub mod render;
pub mod scene_build;
pub mod tier;
pub mod time;
pub mod visual;
pub mod x11;
