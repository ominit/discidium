use std::hash::{DefaultHasher, Hash, Hasher};

fn seed(path: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    hasher.finish()
}

fn color(hue: u64, light: u64) -> String {
    let spread = 90;
    let channel = |shift: u64| {
        let place = (hue + shift) % 360;
        let near = place.min(360 - place);
        light + spread * (180 - near) / 180
    };
    format!(
        "#{:02x}{:02x}{:02x}",
        channel(0).min(255),
        channel(240).min(255),
        channel(120).min(255)
    )
}

fn banner(hue: u64) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="410" viewBox="0 0 1024 410"><rect width="1024" height="410" fill="{sky}"/><circle cx="790" cy="130" r="64" fill="{sun}"/><path d="M0 300 L220 150 L430 320 L640 190 L1024 340 L1024 410 L0 410 Z" fill="{far}"/><path d="M0 360 L300 260 L560 370 L820 280 L1024 370 L1024 410 L0 410 Z" fill="{near}"/></svg>"#,
        sky = color(hue, 60),
        sun = color(hue + 160, 150),
        far = color(hue + 20, 35),
        near = color(hue + 40, 10),
    )
}

fn face(seed: u64) -> String {
    let (hue, hair, coat) = (seed % 360, seed / 360 % 360, seed / 129_600 % 360);
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256"><rect width="256" height="256" fill="{back}"/><circle cx="128" cy="250" r="96" fill="{coat}"/><circle cx="128" cy="118" r="70" fill="{skin}"/><path d="M56 112 A72 72 0 0 1 200 112 L172 92 L92 92 Z" fill="{hair}"/><circle cx="104" cy="122" r="8" fill="#20202a"/><circle cx="152" cy="122" r="8" fill="#20202a"/><path d="M106 150 Q128 170 150 150" stroke="#20202a" stroke-width="6" fill="none"/></svg>"##,
        back = color(hue, 90),
        coat = color(coat, 40),
        skin = color(30, 150),
        hair = color(hair, 20),
    )
}

fn block(hue: u64) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256"><rect width="256" height="256" fill="{back}"/><path d="M128 44 L212 92 L128 140 L44 92 Z" fill="{top}"/><path d="M44 92 L128 140 L128 224 L44 176 Z" fill="{left}"/><path d="M212 92 L128 140 L128 224 L212 176 Z" fill="{right}"/></svg>"#,
        back = color(hue, 20),
        top = color(hue + 100, 140),
        left = color(hue + 100, 80),
        right = color(hue + 100, 40),
    )
}

fn badge(hue: u64) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48"><path d="M24 3 L42 13 L42 35 L24 45 L6 35 L6 13 Z" fill="{fill}"/><circle cx="24" cy="24" r="8" fill="#ffffff"/></svg>"##,
        fill = color(hue, 110),
    )
}

pub(super) fn draw(path: &str) -> String {
    let path = path.split('?').next().unwrap_or_default();
    let seed = seed(path);
    let hue = seed % 360;
    if path.contains("/banners/") {
        banner(hue)
    } else if path.contains("/avatars/") {
        face(seed)
    } else if path.contains("/badge-icons/") || path.contains("/clan-badges/") {
        badge(hue)
    } else {
        block(hue)
    }
}

#[cfg(test)]
mod tests;
