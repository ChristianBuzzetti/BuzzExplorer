// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Draws Boberto to files, to look at him: `look <folder> [gesture] [milliseconds]`.

#![allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    missing_docs,
    reason = "a tool for the developer"
)]

use std::time::Instant;

use arke_boberto::{Boberto, Picture};

fn save(p: &Picture, path: &std::path::Path) {
    let mut pixmap = tiny_skia::Pixmap::new(p.width, p.height).unwrap();
    for (to, c) in pixmap.pixels_mut().iter_mut().zip(p.pixels.chunks(4)) {
        *to = tiny_skia::ColorU8::from_rgba(c[0], c[1], c[2], c[3]).premultiply();
    }
    pixmap.save_png(path).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let folder = std::path::PathBuf::from(&args[1]);
    let start = Instant::now();
    let b = Boberto::new(std::collections::BTreeMap::default(), 7., 1.).unwrap();
    println!("start {:?} {:?}", start.elapsed(), b.take_log());
    let gestures = b.call("listGestures", &serde_json::json!([])).unwrap();
    println!("{gestures}");
    if args.get(2).is_some_and(|a| a == "scenes") {
        let catalog = b.catalog().unwrap();
        println!("{catalog:#?}");
        for (kind, list) in [("a", &catalog.backs), ("b", &catalog.borders)] {
            for (ix, item) in list.iter().enumerate() {
                let p = if kind == "a" {
                    b.back(&item.id, (240., 150.), 1.)
                } else {
                    b.border(&item.id, (240., 150.), 1., 12.)
                };
                save(&p.unwrap(), &folder.join(format!("f{kind}{ix:02}.png")));
            }
        }
        println!("{:?}", b.state().unwrap());
        let wearing = serde_json::json!({ "hat": "limpio", "character": "lava" });
        save(&b.picture(4., &wearing).unwrap(), &folder.join("pose.png"));
        println!(
            "{:#?} {:?} {:?}",
            b.state().unwrap(),
            b.take_log(),
            catalog.hats.len()
        );
        return;
    }
    if let Some(g) = args.get(2) {
        b.set_stage(Some(args.get(4).map_or(9., |u| u.parse().unwrap())));
        println!(
            "{}",
            b.call("playGesture", &serde_json::json!([g])).unwrap()
        );
    }
    let end: f64 = args.get(3).map_or(3000., |t| t.parse().unwrap());
    let (mut t, mut n, mut saved, mut worst, mut spent) = (0., 0, 0., 0., 0.);
    while t < end {
        let at = Instant::now();
        let tick = b.tick(t).unwrap();
        let took = at.elapsed().as_secs_f64() * 1000.;
        spent += took;
        worst = f64::max(worst, took);
        if let Some(Some(p)) = tick.picture {
            n += 1;
            if t >= saved {
                if args.get(4).is_none() || saved == 0. {
                    save(&p, &folder.join(format!("f{t:06.0}.png")));
                }
                saved = t + end / 12.;
            }
        }
        t += tick.next.unwrap_or(1000.).max(16.);
    }
    println!(
        "{n} pictures, {spent:.0} ms, worst {worst:.1} ms, {:?}",
        b.take_log()
    );
}
