use crate::board::CompleteBoard;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const GRID_MM: f64 = 2.54;
const PIN_LEN_GRIDS: i32 = 2; // 5.08 mm
const STUB_LEN_GRIDS: i32 = 2; // 5.08 mm

#[derive(Clone, Debug)]
pub struct KicadComponentMeta {
    pub reference: String,
    pub value: String,
    pub footprint: String,
}

#[derive(Clone, Debug)]
pub struct KicadExportOptions {
    pub title: String,
    pub company: String,
    pub revision: String,
    pub component_meta: Vec<Option<KicadComponentMeta>>,
}

impl Default for KicadExportOptions {
    fn default() -> Self {
        Self {
            title: String::from("caemu board"),
            company: String::from("caemu"),
            revision: String::from("1.0"),
            component_meta: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct KicadExportPaths {
    pub project_file: PathBuf,
    pub schematic_file: PathBuf,
    pub netlist_file: PathBuf,
    pub symbol_lib_file: PathBuf,
    pub sym_lib_table_file: PathBuf,
    pub component_count: usize,
    pub net_count: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

#[derive(Clone)]
struct PinGeom {
    pin_num: usize,
    name: String,
    side: Side,
    x_grid: i32,
    y_grid: i32,
}

#[derive(Clone)]
struct LibSymbolDef {
    lib_name: String,
    half_w_grids: i32,
    top_grids: i32,
    bot_grids: i32,
    pins: Vec<PinGeom>,
}

struct ResolvedComponent {
    comp_idx: usize,
    reference: String,
    value: String,
    footprint: String,
    lib_def_idx: usize,
    pin_wires: Vec<usize>,
    left_label_chars: usize,
    right_label_chars: usize,
}

#[derive(Clone)]
struct PlacedComponent {
    cx_grid: i32,
    cy_grid: i32,
}

struct ExportPlan {
    root_uuid: String,
    lib_defs: Vec<LibSymbolDef>,
    components: Vec<ResolvedComponent>,
    placed: Vec<PlacedComponent>,
    net_names: Vec<Option<String>>,
    ordered_nets: Vec<(usize, String, Vec<(usize, usize)>)>,
    paper: &'static str,
}

#[inline]
fn mm(grids: i32) -> f64 {
    (grids as f64) * GRID_MM
}

fn quote_sexpr(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn quote_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn sanitize_symbol_token(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        String::from("Component")
    } else {
        out
    }
}

fn sanitize_net_name(raw: &str, wire_idx: usize) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+' | '.' | '/' | '~') {
            out.push(ch);
        } else if ch.is_whitespace() || matches!(ch, '"' | '\\' | '(' | ')' | ':') {
            out.push('_');
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        format!("NET_{}", wire_idx)
    } else {
        trimmed.to_string()
    }
}

fn fnv1a_64(data: &[u8], seed: u64) -> u64 {
    let mut hash = seed ^ 0xcbf29ce484222325;
    for &b in data {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn deterministic_uuid(label: &str) -> String {
    let h1 = splitmix64(fnv1a_64(label.as_bytes(), 0x243f6a8885a308d3));
    let h2 = splitmix64(fnv1a_64(label.as_bytes(), 0x13198a2e03707344) ^ h1);
    let mut bytes = [0u8; 16];
    bytes[0..8].copy_from_slice(&h1.to_be_bytes());
    bytes[8..16].copy_from_slice(&h2.to_be_bytes());
    // RFC-4122 version 4, variant 1
    bytes[6] = (bytes[6] & 0x0F) | 0x40;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    )
}

fn infer_footprint(type_name: &str, pin_count: usize) -> String {
    if pin_count == 0 {
        return String::new();
    }
    if pin_count == 1 {
        return String::from("Connector_PinHeader_2.54mm:PinHeader_1x01_P2.54mm_Vertical");
    }
    let lower = type_name.to_ascii_lowercase();
    if (lower.contains("cassette")
        || lower.contains("keyboard")
        || lower.contains("terminal")
        || lower.contains("conn")
        || lower.contains("header"))
        && pin_count <= 40
    {
        return format!(
            "Connector_PinHeader_2.54mm:PinHeader_1x{:02}_P2.54mm_Vertical",
            pin_count
        );
    }
    match pin_count {
        4 => String::from("Package_DIP:DIP-4_W7.62mm"),
        6 => String::from("Package_DIP:DIP-6_W7.62mm"),
        8 => String::from("Package_DIP:DIP-8_W7.62mm"),
        10 => String::from("Package_DIP:DIP-10_W7.62mm"),
        12 => String::from("Package_DIP:DIP-12_W7.62mm"),
        14 => String::from("Package_DIP:DIP-14_W7.62mm"),
        16 => String::from("Package_DIP:DIP-16_W7.62mm"),
        18 => String::from("Package_DIP:DIP-18_W7.62mm"),
        20 => String::from("Package_DIP:DIP-20_W7.62mm"),
        22 => String::from("Package_DIP:DIP-22_W7.62mm"),
        24 => String::from("Package_DIP:DIP-24_W15.24mm"),
        26 => String::from("Package_DIP:DIP-26_W15.24mm"),
        28 => String::from("Package_DIP:DIP-28_W15.24mm"),
        32 => String::from("Package_DIP:DIP-32_W15.24mm"),
        40 => String::from("Package_DIP:DIP-40_W15.24mm"),
        42 => String::from("Package_DIP:DIP-42_W15.24mm"),
        48 => String::from("Package_DIP:DIP-48_W15.24mm"),
        64 => String::from("Package_DIP:DIP-64_W15.24mm"),
        2..=10 => format!(
            "Connector_PinHeader_2.54mm:PinHeader_1x{:02}_P2.54mm_Vertical",
            pin_count
        ),
        n if n <= 22 => format!("caemu:DIP-{}_W7.62mm", n),
        n => format!("caemu:DIP-{}_W15.24mm", n),
    }
}

fn generate_custom_dip_kicad_mod(fp_name: &str, pin_count: usize, row_spacing_mm: f64) -> String {
    let left_count = (pin_count + 1) / 2;
    let y_bot = ((left_count.saturating_sub(1)) as f64) * GRID_MM;
    let mid_x = row_spacing_mm * 0.5;
    let silk_x0 = 1.16f64;
    let silk_x1 = (row_spacing_mm - 1.16).max(silk_x0 + 1.0);
    let fab_x0 = 1.26f64;
    let fab_x1 = (row_spacing_mm - 1.26).max(fab_x0 + 1.0);
    let cy_x0 = -1.05f64;
    let cy_x1 = row_spacing_mm + 1.05;

    let mut out = String::with_capacity(4096);
    let _ = writeln!(out, "(footprint {}", quote_sexpr(fp_name));
    out.push_str("\t(version 20240108)\n");
    out.push_str("\t(generator \"caemu\")\n");
    out.push_str("\t(generator_version \"0.1\")\n");
    out.push_str("\t(layer \"F.Cu\")\n");
    let _ = writeln!(
        out,
        "\t(descr \"{}-lead through-hole DIP package, row spacing {:.2}mm\")",
        pin_count, row_spacing_mm
    );
    out.push_str("\t(property \"Reference\" \"REF**\"\n");
    let _ = writeln!(out, "\t\t(at {:.2} -2.54 0)", mid_x);
    out.push_str("\t\t(layer \"F.SilkS\")\n");
    out.push_str("\t\t(effects (font (size 1 1) (thickness 0.15)))\n");
    out.push_str("\t)\n");
    let _ = writeln!(out, "\t(property \"Value\" {}", quote_sexpr(fp_name));
    let _ = writeln!(out, "\t\t(at {:.2} {:.2} 0)", mid_x, y_bot + 2.54);
    out.push_str("\t\t(layer \"F.Fab\")\n");
    out.push_str("\t\t(effects (font (size 1 1) (thickness 0.15)))\n");
    out.push_str("\t)\n");
    out.push_str("\t(attr through_hole)\n");
    out.push_str("\t(duplicate_pad_numbers_are_jumpers no)\n");

    let _ = writeln!(
        out,
        "\t(fp_rect (start {:.2} -1.33) (end {:.2} {:.2}) (stroke (width 0.12) (type solid)) (fill no) (layer \"F.SilkS\"))",
        silk_x0, silk_x1, y_bot + 1.33
    );
    let _ = writeln!(
        out,
        "\t(fp_arc (start {:.2} -1.33) (mid {:.2} -0.33) (end {:.2} -1.33) (stroke (width 0.12) (type solid)) (layer \"F.SilkS\"))",
        mid_x - 1.0, mid_x, mid_x + 1.0
    );
    let _ = writeln!(
        out,
        "\t(fp_rect (start {:.2} -1.27) (end {:.2} {:.2}) (stroke (width 0.10) (type solid)) (fill no) (layer \"F.Fab\"))",
        fab_x0, fab_x1, y_bot + 1.27
    );
    let _ = writeln!(
        out,
        "\t(fp_rect (start {:.2} -1.55) (end {:.2} {:.2}) (stroke (width 0.05) (type solid)) (fill no) (layer \"F.CrtYd\"))",
        cy_x0, cy_x1, y_bot + 1.55
    );

    for i in 0..left_count {
        let pin_num = i + 1;
        let shape = if pin_num == 1 { "rect" } else { "circle" };
        let y = (i as f64) * GRID_MM;
        let _ = writeln!(
            out,
            "\t(pad \"{}\" thru_hole {} (at 0 {:.2}) (size 1.6 1.6) (drill 0.8) (layers \"*.Cu\" \"*.Mask\") (remove_unused_layers no))",
            pin_num, shape, y
        );
    }
    for (k, pin_num) in ((left_count + 1)..=pin_count).enumerate() {
        let row = (left_count - 1) - k;
        let y = (row as f64) * GRID_MM;
        let _ = writeln!(
            out,
            "\t(pad \"{}\" thru_hole circle (at {:.2} {:.2}) (size 1.6 1.6) (drill 0.8) (layers \"*.Cu\" \"*.Mask\") (remove_unused_layers no))",
            pin_num, row_spacing_mm, y
        );
    }

    out.push_str("\t(embedded_fonts no)\n");
    out.push_str(")\n");
    out
}

fn default_ref_prefix(type_name: &str) -> &'static str {
    let lower = type_name.to_ascii_lowercase();
    if lower.contains("clock") || lower.contains("xtal") {
        "X"
    } else if lower.contains("logicsource") {
        "PWR"
    } else if lower.contains("buzzer") {
        "SP"
    } else if lower.contains("keyboard") || lower.contains("cassette") || lower.contains("terminal")
    {
        "J"
    } else {
        "U"
    }
}

fn build_lib_symbol(lib_name: &str, pin_names: &[String]) -> LibSymbolDef {
    let n = pin_names.len();
    let max_left_len: usize;
    let max_right_len: usize;
    let rows: usize;

    let mut pins = Vec::with_capacity(n);

    if n == 0 {
        rows = 1;
        max_left_len = 0;
        max_right_len = 0;
    } else if n == 1 {
        rows = 1;
        max_left_len = 0;
        max_right_len = pin_names[0].len();
    } else {
        let left_count = (n + 1) / 2;
        rows = left_count;
        max_left_len = pin_names[..left_count]
            .iter()
            .map(|s| s.len())
            .max()
            .unwrap_or(0);
        max_right_len = pin_names[left_count..]
            .iter()
            .map(|s| s.len())
            .max()
            .unwrap_or(0);
    }

    // Estimate width in 2.54mm grids (~0.62 grids per monospace char so names never touch)
    let combined_chars = if n <= 1 {
        max_right_len.max(4)
    } else {
        max_left_len + max_right_len + 2
    };
    let half_w_grids = (((combined_chars as f64) * 0.34).ceil() as i32).max(3);
    let y_start = (rows as i32) / 2;
    let top_grids = y_start + 1;
    let bot_grids = y_start - (rows as i32) - 1;

    if n == 1 {
        pins.push(PinGeom {
            pin_num: 1,
            name: pin_names[0].clone(),
            side: Side::Right,
            x_grid: half_w_grids + PIN_LEN_GRIDS,
            y_grid: y_start,
        });
    } else if n >= 2 {
        let left_count = (n + 1) / 2;
        for i in 0..left_count {
            let y_grid = y_start - (i as i32);
            pins.push(PinGeom {
                pin_num: i + 1,
                name: pin_names[i].clone(),
                side: Side::Left,
                x_grid: -(half_w_grids + PIN_LEN_GRIDS),
                y_grid,
            });
        }
        for (k, i) in (left_count..n).enumerate() {
            // DIP pin numbering: left 1..=left_count top->bottom, right left_count+1..=N bottom->top
            let row = (rows - 1) - k;
            let y_grid = y_start - (row as i32);
            pins.push(PinGeom {
                pin_num: i + 1,
                name: pin_names[i].clone(),
                side: Side::Right,
                x_grid: half_w_grids + PIN_LEN_GRIDS,
                y_grid,
            });
        }
    }

    LibSymbolDef {
        lib_name: lib_name.to_string(),
        half_w_grids,
        top_grids,
        bot_grids,
        pins,
    }
}

#[derive(Clone, Copy)]
struct BoxExtent {
    left_reach: i32,
    right_reach: i32,
    top_reach: i32,
    bot_reach: i32,
}

fn pack_for_width(
    extents: &[BoxExtent],
    margin_x: i32,
    margin_y: i32,
    max_x_grid: i32,
    gap_x: i32,
    gap_y: i32,
) -> (Vec<PlacedComponent>, i32, i32) {
    let mut placed = vec![PlacedComponent { cx_grid: 0, cy_grid: 0 }; extents.len()];
    let mut cur_x = margin_x;
    let mut max_used_x = margin_x;
    let mut max_used_y = margin_y;
    let mut row_indices: Vec<usize> = Vec::new();
    let mut row_top_y = margin_y;
    let mut row_max_top = 0i32;

    let finalize_row = |row_indices: &mut Vec<usize>,
                        placed: &mut [PlacedComponent],
                        row_top_y: i32,
                        row_max_top: i32,
                        max_used_y: &mut i32| {
        if row_indices.is_empty() {
            return row_top_y;
        }
        let cy = row_top_y + row_max_top;
        let mut row_bot = cy;
        for &idx in row_indices.iter() {
            placed[idx].cy_grid = cy;
            row_bot = row_bot.max(cy + extents[idx].bot_reach);
        }
        *max_used_y = (*max_used_y).max(row_bot);
        row_indices.clear();
        row_bot + gap_y
    };

    for (idx, ext) in extents.iter().enumerate() {
        let total_w = ext.left_reach + ext.right_reach;
        if !row_indices.is_empty() && cur_x + total_w > max_x_grid {
            row_top_y = finalize_row(
                &mut row_indices,
                &mut placed,
                row_top_y,
                row_max_top,
                &mut max_used_y,
            );
            cur_x = margin_x;
            row_max_top = 0;
        }
        let cx = cur_x + ext.left_reach;
        placed[idx].cx_grid = cx;
        row_indices.push(idx);
        row_max_top = row_max_top.max(ext.top_reach);
        cur_x += total_w + gap_x;
        max_used_x = max_used_x.max(cx + ext.right_reach);
    }
    let _ = finalize_row(
        &mut row_indices,
        &mut placed,
        row_top_y,
        row_max_top,
        &mut max_used_y,
    );

    (placed, max_used_x, max_used_y)
}

fn build_export_plan(board: &CompleteBoard, opts: &KicadExportOptions) -> ExportPlan {
    let comp_count = board.component_count();
    let wire_count = board.wire_count();

    let mut wire_pins: Vec<Vec<(usize, usize)>> = vec![Vec::new(); wire_count];
    for comp_idx in 0..comp_count {
        let wires = board.component_pin_wires(comp_idx);
        for (pin_idx0, &wire_id) in wires.iter().enumerate() {
            if let Some(list) = wire_pins.get_mut(wire_id) {
                list.push((comp_idx, pin_idx0 + 1));
            }
        }
    }

    // Resolve unique net names for all wires connected to >= 2 pins.
    let mut used_net_names: HashSet<String> = HashSet::new();
    let mut net_names: Vec<Option<String>> = vec![None; wire_count];
    let mut ordered_nets: Vec<(usize, String, Vec<(usize, usize)>)> = Vec::new();
    for (wire_id, pins) in wire_pins.iter().enumerate() {
        if pins.len() < 2 {
            continue;
        }
        let base = sanitize_net_name(board.wire_name(wire_id), wire_id);
        let final_name = if used_net_names.insert(base.clone()) {
            base
        } else {
            let mut candidate = format!("{}_{}", base, wire_id);
            while !used_net_names.insert(candidate.clone()) {
                candidate.push('_');
            }
            candidate
        };
        net_names[wire_id] = Some(final_name.clone());
        ordered_nets.push((wire_id, final_name, pins.clone()));
    }

    // Resolve component metadata + deduplicate library symbols by (lib_token, pin_names).
    let mut used_refs: HashSet<String> = HashSet::new();
    for comp_idx in 0..comp_count {
        if let Some(Some(meta)) = opts.component_meta.get(comp_idx) {
            let trimmed = meta.reference.trim();
            if !trimmed.is_empty() {
                used_refs.insert(trimmed.to_string());
            }
        }
    }
    let mut prefix_counters: HashMap<&'static str, usize> = HashMap::new();
    let mut lib_defs: Vec<LibSymbolDef> = Vec::new();
    let mut lib_key_to_idx: HashMap<(String, Vec<String>), usize> = HashMap::new();
    let mut used_lib_names: HashSet<String> = HashSet::new();
    let mut components = Vec::with_capacity(comp_count);

    for comp_idx in 0..comp_count {
        let raw_type = board.component_type_name(comp_idx);
        let type_name = if raw_type.is_empty() {
            "Component"
        } else {
            raw_type
        };
        let pin_names = board.component_pin_names(comp_idx).to_vec();
        let pin_wires = board.component_pin_wires(comp_idx);

        let override_meta = opts.component_meta.get(comp_idx).and_then(|o| o.as_ref());
        let reference = if let Some(m) = override_meta {
            let r = m.reference.trim();
            if !r.is_empty() {
                r.to_string()
            } else {
                allocate_default_ref(type_name, &mut prefix_counters, &mut used_refs)
            }
        } else {
            allocate_default_ref(type_name, &mut prefix_counters, &mut used_refs)
        };
        let value = override_meta
            .map(|m| m.value.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| type_name.to_string());
        let footprint = override_meta
            .map(|m| m.footprint.trim().to_string())
            .unwrap_or_else(|| infer_footprint(type_name, pin_wires.len()));

        let base_lib = sanitize_symbol_token(type_name);
        let key = (base_lib.clone(), pin_names.clone());
        let lib_def_idx = if let Some(&idx) = lib_key_to_idx.get(&key) {
            idx
        } else {
            let mut lib_name = base_lib.clone();
            let mut suffix = 2usize;
            while !used_lib_names.insert(lib_name.clone()) {
                lib_name = format!("{}_{}", base_lib, suffix);
                suffix += 1;
            }
            let idx = lib_defs.len();
            lib_defs.push(build_lib_symbol(&lib_name, &pin_names));
            lib_key_to_idx.insert(key, idx);
            idx
        };

        let def = &lib_defs[lib_def_idx];
        let mut left_label_chars = 0usize;
        let mut right_label_chars = 0usize;
        for pg in &def.pins {
            if let Some(&wire_id) = pin_wires.get(pg.pin_num - 1) {
                if let Some(Some(net_name)) = net_names.get(wire_id) {
                    match pg.side {
                        Side::Left => left_label_chars = left_label_chars.max(net_name.len()),
                        Side::Right => right_label_chars = right_label_chars.max(net_name.len()),
                    }
                }
            }
        }

        components.push(ResolvedComponent {
            comp_idx,
            reference,
            value,
            footprint,
            lib_def_idx,
            pin_wires,
            left_label_chars,
            right_label_chars,
        });
    }

    // Place components cleanly in rows on a 2.54mm grid with generous room for stubs + global labels.
    // Note: in sheet coordinates (+Y down), top extent = top_grids, bottom extent = -bot_grids.
    let margin_x = 12i32;
    let margin_y = 12i32;
    let gap_x = 6i32;
    let gap_y = 7i32;

    let extents: Vec<BoxExtent> = components
        .iter()
        .map(|c| {
            let def = &lib_defs[c.lib_def_idx];
            let l_lbl = if c.left_label_chars > 0 {
                STUB_LEN_GRIDS + ((c.left_label_chars as f64) * 0.65).ceil() as i32 + 2
            } else {
                2
            };
            let r_lbl = if c.right_label_chars > 0 {
                STUB_LEN_GRIDS + ((c.right_label_chars as f64) * 0.65).ceil() as i32 + 2
            } else {
                2
            };
            let left_reach = def.half_w_grids + PIN_LEN_GRIDS + l_lbl;
            let right_reach = def.half_w_grids + PIN_LEN_GRIDS + r_lbl;
            // In sheet space (+Y down), library top_grids maps to cy - top_grids; bot_grids maps to cy - bot_grids.
            let top_reach = def.top_grids + 3; // extra headroom for Reference text above symbol
            let bot_reach = (-def.bot_grids) + 3; // extra room for Value text below symbol
            BoxExtent {
                left_reach,
                right_reach,
                top_reach,
                bot_reach,
            }
        })
        .collect();

    const ISO_PAPERS: [(&str, f64, f64); 5] = [
        ("A4", 297.0, 210.0),
        ("A3", 420.0, 297.0),
        ("A2", 594.0, 420.0),
        ("A1", 841.0, 594.0),
        ("A0", 1189.0, 841.0),
    ];

    let mut chosen_paper = "A0";
    let mut chosen_placed = Vec::new();
    for &(name, w_mm, h_mm) in &ISO_PAPERS {
        let usable_max_x = ((w_mm - 16.0) / GRID_MM).floor() as i32;
        let usable_max_y = ((h_mm - 28.0) / GRID_MM).floor() as i32;
        let (candidate_placed, max_used_x, max_used_y) =
            pack_for_width(&extents, margin_x, margin_y, usable_max_x, gap_x, gap_y);
        chosen_paper = name;
        chosen_placed = candidate_placed;
        if max_used_x <= usable_max_x && max_used_y <= usable_max_y {
            break;
        }
    }

    ExportPlan {
        root_uuid: deterministic_uuid("root"),
        lib_defs,
        components,
        placed: chosen_placed,
        net_names,
        ordered_nets,
        paper: chosen_paper,
    }
}

fn allocate_default_ref(
    type_name: &str,
    prefix_counters: &mut HashMap<&'static str, usize>,
    used_refs: &mut HashSet<String>,
) -> String {
    let prefix = default_ref_prefix(type_name);
    let counter = prefix_counters.entry(prefix).or_insert(0);
    loop {
        *counter += 1;
        let candidate = format!("{}{}", prefix, *counter);
        if used_refs.insert(candidate.clone()) {
            return candidate;
        }
    }
}

fn write_symbol_def(out: &mut String, def: &LibSymbolDef, prefix_lib: bool, indent: &str) {
    let sym_id = if prefix_lib {
        format!("caemu:{}", def.lib_name)
    } else {
        def.lib_name.clone()
    };
    let _ = writeln!(out, "{}(symbol {}", indent, quote_sexpr(&sym_id));
    let _ = writeln!(out, "{}  (pin_names (offset 1.016))", indent);
    let _ = writeln!(out, "{}  (exclude_from_sim no)", indent);
    let _ = writeln!(out, "{}  (in_bom yes)", indent);
    let _ = writeln!(out, "{}  (on_board yes)", indent);
    let _ = writeln!(
        out,
        "{}  (property \"Reference\" \"U\" (at 0 {:.2} 0)\n{}    (effects (font (size 1.27 1.27)))\n{}  )",
        indent,
        mm(def.top_grids + 1),
        indent,
        indent
    );
    let _ = writeln!(
        out,
        "{}  (property \"Value\" {} (at 0 {:.2} 0)\n{}    (effects (font (size 1.27 1.27)))\n{}  )",
        indent,
        quote_sexpr(&def.lib_name),
        mm(def.bot_grids - 1),
        indent,
        indent
    );
    let _ = writeln!(
        out,
        "{}  (property \"Footprint\" \"\" (at 0 0 0)\n{}    (effects (font (size 1.27 1.27)) (hide yes))\n{}  )",
        indent, indent, indent
    );
    let _ = writeln!(
        out,
        "{}  (property \"Datasheet\" \"\" (at 0 0 0)\n{}    (effects (font (size 1.27 1.27)) (hide yes))\n{}  )",
        indent, indent, indent
    );

    let body_sub = format!("{}_0_1", def.lib_name);
    let _ = writeln!(out, "{}  (symbol {}", indent, quote_sexpr(&body_sub));
    let _ = writeln!(
        out,
        "{}    (rectangle (start {:.2} {:.2}) (end {:.2} {:.2})\n{}      (stroke (width 0.254) (type default))\n{}      (fill (type background))\n{}    )",
        indent,
        mm(-def.half_w_grids),
        mm(def.top_grids),
        mm(def.half_w_grids),
        mm(def.bot_grids),
        indent,
        indent,
        indent
    );
    let _ = writeln!(out, "{}  )", indent);

    let pins_sub = format!("{}_1_1", def.lib_name);
    let _ = writeln!(out, "{}  (symbol {}", indent, quote_sexpr(&pins_sub));
    for pg in &def.pins {
        let angle = match pg.side {
            Side::Left => 0,
            Side::Right => 180,
        };
        let _ = writeln!(
            out,
            "{}    (pin passive line (at {:.2} {:.2} {}) (length {:.2})\n{}      (name {} (effects (font (size 1.016 1.016))))\n{}      (number {} (effects (font (size 1.016 1.016))))\n{}    )",
            indent,
            mm(pg.x_grid),
            mm(pg.y_grid),
            angle,
            mm(PIN_LEN_GRIDS),
            indent,
            quote_sexpr(&pg.name),
            indent,
            quote_sexpr(&pg.pin_num.to_string()),
            indent
        );
    }
    let _ = writeln!(out, "{}  )", indent);
    let _ = writeln!(out, "{})", indent);
}

fn write_lib_symbols(out: &mut String, lib_defs: &[LibSymbolDef]) {
    out.push_str("  (lib_symbols\n");
    for def in lib_defs {
        write_symbol_def(out, def, true, "    ");
    }
    out.push_str("  )\n");
}

impl CompleteBoard {
    pub fn export_kicad_symbol_lib(&self, opts: &KicadExportOptions) -> String {
        let plan = build_export_plan(self, opts);
        let mut out = String::with_capacity(8 * 1024);
        out.push_str("(kicad_symbol_lib\n");
        out.push_str("  (version 20231120)\n");
        out.push_str("  (generator \"caemu\")\n");
        out.push_str("  (generator_version \"0.1\")\n");
        for def in &plan.lib_defs {
            write_symbol_def(&mut out, def, false, "  ");
        }
        out.push_str(")\n");
        out
    }
    pub fn export_kicad_schematic(&self, project_name: &str, opts: &KicadExportOptions) -> String {
        let plan = build_export_plan(self, opts);
        let mut out = String::with_capacity(16 * 1024);

        out.push_str("(kicad_sch\n");
        out.push_str("  (version 20231120)\n");
        out.push_str("  (generator \"caemu\")\n");
        out.push_str("  (generator_version \"0.1\")\n");
        let _ = writeln!(out, "  (uuid {})", quote_sexpr(&plan.root_uuid));
        let _ = writeln!(out, "  (paper {})", quote_sexpr(plan.paper));
        out.push_str("  (title_block\n");
        let _ = writeln!(out, "    (title {})", quote_sexpr(&opts.title));
        let _ = writeln!(out, "    (rev {})", quote_sexpr(&opts.revision));
        let _ = writeln!(out, "    (company {})", quote_sexpr(&opts.company));
        out.push_str("    (comment 1 \"Generated by caemu cycle-accurate hardware emulator\")\n");
        out.push_str("  )\n\n");

        write_lib_symbols(&mut out, &plan.lib_defs);
        out.push('\n');

        // Wires, net global_labels, and no_connect markers on sheet
        for (comp, pos) in plan.components.iter().zip(plan.placed.iter()) {
            let def = &plan.lib_defs[comp.lib_def_idx];
            for pg in &def.pins {
                // Sheet coordinates invert library +Y
                let px_g = pos.cx_grid + pg.x_grid;
                let py_g = pos.cy_grid - pg.y_grid;
                let wire_id = comp.pin_wires.get(pg.pin_num - 1).copied();
                let connected_net = wire_id.and_then(|w| plan.net_names.get(w)).and_then(|n| n.as_deref());

                if let Some(net_name) = connected_net {
                    let (stub_x_g, angle, justify) = match pg.side {
                        Side::Left => (px_g - STUB_LEN_GRIDS, 180, "right"),
                        Side::Right => (px_g + STUB_LEN_GRIDS, 0, "left"),
                    };
                    let w_uuid = deterministic_uuid(&format!("wire:{}:{}", comp.comp_idx, pg.pin_num));
                    let l_uuid = deterministic_uuid(&format!("lbl:{}:{}", comp.comp_idx, pg.pin_num));
                    let _ = writeln!(
                        out,
                        "  (wire (pts (xy {:.2} {:.2}) (xy {:.2} {:.2}))\n    (stroke (width 0) (type default))\n    (uuid {})\n  )",
                        mm(px_g),
                        mm(py_g),
                        mm(stub_x_g),
                        mm(py_g),
                        quote_sexpr(&w_uuid)
                    );
                    let _ = writeln!(
                        out,
                        "  (global_label {} (shape bidirectional) (at {:.2} {:.2} {}) (fields_autoplaced yes)\n    (effects (font (size 1.27 1.27)) (justify {}))\n    (uuid {})\n  )",
                        quote_sexpr(net_name),
                        mm(stub_x_g),
                        mm(py_g),
                        angle,
                        justify,
                        quote_sexpr(&l_uuid)
                    );
                } else {
                    let nc_uuid = deterministic_uuid(&format!("nc:{}:{}", comp.comp_idx, pg.pin_num));
                    let _ = writeln!(
                        out,
                        "  (no_connect (at {:.2} {:.2}) (uuid {}))",
                        mm(px_g),
                        mm(py_g),
                        quote_sexpr(&nc_uuid)
                    );
                }
            }
        }
        out.push('\n');

        // Symbol instances
        for (comp, pos) in plan.components.iter().zip(plan.placed.iter()) {
            let def = &plan.lib_defs[comp.lib_def_idx];
            let full_id = format!("caemu:{}", def.lib_name);
            let sym_uuid = deterministic_uuid(&format!("sym:{}", comp.comp_idx));
            let ref_y = pos.cy_grid - (def.top_grids + 1);
            let val_y = pos.cy_grid - (def.bot_grids - 1);

            let _ = writeln!(
                out,
                "  (symbol (lib_id {}) (at {:.2} {:.2} 0) (unit 1)\n    (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no) (fields_autoplaced yes)\n    (uuid {})",
                quote_sexpr(&full_id),
                mm(pos.cx_grid),
                mm(pos.cy_grid),
                quote_sexpr(&sym_uuid)
            );
            let _ = writeln!(
                out,
                "    (property \"Reference\" {} (at {:.2} {:.2} 0)\n      (effects (font (size 1.27 1.27)))\n    )",
                quote_sexpr(&comp.reference),
                mm(pos.cx_grid),
                mm(ref_y)
            );
            let _ = writeln!(
                out,
                "    (property \"Value\" {} (at {:.2} {:.2} 0)\n      (effects (font (size 1.27 1.27)))\n    )",
                quote_sexpr(&comp.value),
                mm(pos.cx_grid),
                mm(val_y)
            );
            let _ = writeln!(
                out,
                "    (property \"Footprint\" {} (at {:.2} {:.2} 0)\n      (effects (font (size 1.27 1.27)) (hide yes))\n    )",
                quote_sexpr(&comp.footprint),
                mm(pos.cx_grid),
                mm(pos.cy_grid)
            );
            let _ = writeln!(
                out,
                "    (property \"Datasheet\" \"\" (at {:.2} {:.2} 0)\n      (effects (font (size 1.27 1.27)) (hide yes))\n    )",
                mm(pos.cx_grid),
                mm(pos.cy_grid)
            );

            for pg in &def.pins {
                let pin_uuid =
                    deterministic_uuid(&format!("sym:{}:pin:{}", comp.comp_idx, pg.pin_num));
                let _ = writeln!(
                    out,
                    "    (pin {} (uuid {}))",
                    quote_sexpr(&pg.pin_num.to_string()),
                    quote_sexpr(&pin_uuid)
                );
            }

            let root_path = format!("/{}", plan.root_uuid);
            out.push_str("    (instances\n");
            let _ = writeln!(out, "      (project {}", quote_sexpr(project_name));
            let _ = writeln!(
                out,
                "        (path {} (reference {}) (unit 1))",
                quote_sexpr(&root_path),
                quote_sexpr(&comp.reference)
            );
            out.push_str("      )\n");
            out.push_str("    )\n");
            out.push_str("  )\n");
        }

        out.push_str("\n  (sheet_instances\n");
        out.push_str("    (path \"/\" (page \"1\"))\n");
        out.push_str("  )\n");
        out.push_str(")\n");
        out
    }

    pub fn export_kicad_netlist(&self, project_name: &str, opts: &KicadExportOptions) -> String {
        let plan = build_export_plan(self, opts);
        let mut out = String::with_capacity(16 * 1024);
        let sch_source = format!("{}.kicad_sch", project_name);

        out.push_str("(export (version \"E\")\n");
        out.push_str("  (design\n");
        let _ = writeln!(out, "    (source {})", quote_sexpr(&sch_source));
        let _ = writeln!(out, "    (tool {})", quote_sexpr("caemu 0.1"));
        out.push_str("  )\n");

        out.push_str("  (components\n");
        for comp in &plan.components {
            let def = &plan.lib_defs[comp.lib_def_idx];
            let sym_uuid = deterministic_uuid(&format!("sym:{}", comp.comp_idx));
            let _ = writeln!(out, "    (comp (ref {})", quote_sexpr(&comp.reference));
            let _ = writeln!(out, "      (value {})", quote_sexpr(&comp.value));
            if !comp.footprint.is_empty() {
                let _ = writeln!(out, "      (footprint {})", quote_sexpr(&comp.footprint));
            }
            let _ = writeln!(
                out,
                "      (libsource (lib \"caemu\") (part {}) (description \"\"))",
                quote_sexpr(&def.lib_name)
            );
            out.push_str("      (sheetpath (names \"/\") (tstamps \"/\"))\n");
            let _ = writeln!(out, "      (tstamps {})", quote_sexpr(&sym_uuid));
            out.push_str("    )\n");
        }
        out.push_str("  )\n");

        out.push_str("  (libparts\n");
        for def in &plan.lib_defs {
            let _ = writeln!(
                out,
                "    (libpart (lib \"caemu\") (part {})",
                quote_sexpr(&def.lib_name)
            );
            out.push_str("      (pins\n");
            for pg in &def.pins {
                let _ = writeln!(
                    out,
                    "        (pin (num {}) (name {}) (type \"passive\"))",
                    quote_sexpr(&pg.pin_num.to_string()),
                    quote_sexpr(&pg.name)
                );
            }
            out.push_str("      )\n");
            out.push_str("    )\n");
        }
        out.push_str("  )\n");

        out.push_str("  (libraries\n");
        out.push_str("    (library (logical \"caemu\")\n");
        out.push_str("      (uri \"caemu.kicad_sym\")\n");
        out.push_str("    )\n");
        out.push_str("  )\n");

        out.push_str("  (nets\n");
        for (idx, (_, net_name, pins)) in plan.ordered_nets.iter().enumerate() {
            let code = (idx + 1).to_string();
            let _ = writeln!(
                out,
                "    (net (code {}) (name {})",
                quote_sexpr(&code),
                quote_sexpr(net_name)
            );
            for &(comp_idx, pin_1based) in pins {
                let comp = &plan.components[comp_idx];
                let pin_names = self.component_pin_names(comp_idx);
                let p_name = pin_names
                    .get(pin_1based - 1)
                    .map(|s| s.as_str())
                    .unwrap_or("");
                let _ = writeln!(
                    out,
                    "      (node (ref {}) (pin {}) (pinfunction {}) (pintype \"passive\"))",
                    quote_sexpr(&comp.reference),
                    quote_sexpr(&pin_1based.to_string()),
                    quote_sexpr(p_name)
                );
            }
            out.push_str("    )\n");
        }
        out.push_str("  )\n");
        out.push_str(")\n");
        out
    }

    pub fn export_kicad_project(
        &self,
        dir: &Path,
        project_name: &str,
        opts: &KicadExportOptions,
    ) -> io::Result<KicadExportPaths> {
        fs::create_dir_all(dir)?;
        let clean_proj = sanitize_symbol_token(project_name);

        let project_file = dir.join(format!("{}.kicad_pro", clean_proj));
        let schematic_file = dir.join(format!("{}.kicad_sch", clean_proj));
        let netlist_file = dir.join(format!("{}.net", clean_proj));
        let symbol_lib_file = dir.join("caemu.kicad_sym");
        let sym_lib_table_file = dir.join("sym-lib-table");

        let plan = build_export_plan(self, opts);
        let sch_text = self.export_kicad_schematic(&clean_proj, opts);
        let net_text = self.export_kicad_netlist(&clean_proj, opts);
        let sym_lib_text = self.export_kicad_symbol_lib(opts);
        let sym_lib_table_text = "(sym_lib_table\n  (version 7)\n  (lib (name \"caemu\")(type \"KiCad\")(uri \"${KIPRJMOD}/caemu.kicad_sym\")(options \"\")(descr \"caemu generated symbols\"))\n)\n";

        let pro_filename = format!("{}.kicad_pro", clean_proj);
        let pro_text = format!(
            "{{\n  \"board\": {{\n    \"design_settings\": {{}},\n    \"layer_presets\": []\n  }},\n  \"meta\": {{\n    \"filename\": {},\n    \"version\": 1\n  }},\n  \"net_settings\": {{\n    \"classes\": [\n      {{\n        \"name\": \"Default\"\n      }}\n    ]\n  }},\n  \"schematic\": {{\n    \"legacy_lib_dir\": \"\",\n    \"legacy_lib_list\": []\n  }},\n  \"sheets\": [\n    [\n      {},\n      \"Root\"\n    ]\n  ]\n}}\n",
            quote_json(&pro_filename),
            quote_json(&plan.root_uuid)
        );

        fs::write(&project_file, pro_text)?;
        fs::write(&schematic_file, sch_text)?;
        fs::write(&netlist_file, net_text)?;
        fs::write(&symbol_lib_file, sym_lib_text)?;
        fs::write(&sym_lib_table_file, sym_lib_table_text)?;

        let mut custom_fps: HashMap<String, (usize, f64)> = HashMap::new();
        for comp in &plan.components {
            if let Some(fp_name) = comp.footprint.strip_prefix("caemu:") {
                let row_spacing = if fp_name.contains("W7.62") {
                    7.62
                } else {
                    15.24
                };
                custom_fps
                    .entry(fp_name.to_string())
                    .or_insert((comp.pin_wires.len(), row_spacing));
            }
        }
        if !custom_fps.is_empty() {
            let pretty_dir = dir.join("caemu.pretty");
            fs::create_dir_all(&pretty_dir)?;
            for (fp_name, (pin_count, row_spacing)) in &custom_fps {
                let fp_text = generate_custom_dip_kicad_mod(fp_name, *pin_count, *row_spacing);
                fs::write(pretty_dir.join(format!("{}.kicad_mod", fp_name)), fp_text)?;
            }
            let fp_lib_table_text = "(fp_lib_table\n  (version 7)\n  (lib (name \"caemu\")(type \"KiCad\")(uri \"${KIPRJMOD}/caemu.pretty\")(options \"\")(descr \"caemu generated footprints\"))\n)\n";
            fs::write(dir.join("fp-lib-table"), fp_lib_table_text)?;
        }

        Ok(KicadExportPaths {
            project_file,
            schematic_file,
            netlist_file,
            symbol_lib_file,
            sym_lib_table_file,
            component_count: plan.components.len(),
            net_count: plan.ordered_nets.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Board;
    use crate::bus::{Bus, Signal};
    use crate::component::{Component, Connect, In, Out};
    use crate::delay::Delay;
    use std::cell::RefCell;
    use std::rc::Rc;

    pub fn check_sexpr_balanced(text: &str) -> Result<usize, String> {
        let mut depth = 0i32;
        let mut top_forms = 0usize;
        let mut in_string = false;
        let mut escaped = false;

        for (byte_idx, ch) in text.char_indices() {
            if in_string {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    in_string = false;
                }
                continue;
            }
            match ch {
                '"' => in_string = true,
                '(' => {
                    if depth == 0 {
                        top_forms += 1;
                    }
                    depth += 1;
                }
                ')' => {
                    depth -= 1;
                    if depth < 0 {
                        return Err(format!("Unmatched ')' at byte {}", byte_idx));
                    }
                }
                _ => {}
            }
        }
        if in_string {
            return Err(String::from("Unterminated string literal"));
        }
        if escaped {
            return Err(String::from("Dangling escape at EOF"));
        }
        if depth != 0 {
            return Err(format!("Unclosed '(' depth={}", depth));
        }
        Ok(top_forms)
    }

    struct DummyChipA {
        pins: [Out; 3],
    }
    impl DummyChipA {
        fn new() -> Rc<RefCell<Self>> {
            Rc::new(RefCell::new(Self {
                pins: [Out::new(1), Out::new(2), Out::new(3)],
            }))
        }
    }
    impl Connect for DummyChipA {
        fn connect(&mut self, bus: Rc<RefCell<Bus>>) {
            for p in &mut self.pins {
                p.connect(bus.clone());
            }
        }
        fn get_name(&self, id: usize) -> String {
            match id {
                1 => String::from("DUP"),
                2 => String::from("DUP"),
                _ => String::from("NC_PIN"),
            }
        }
    }
    impl Component for DummyChipA {
        fn eval(&mut self) -> Delay {
            self.pins[0].set(Signal::ONE);
            Delay::no_delay()
        }
    }

    struct DummyChipB {
        pins: [In; 2],
    }
    impl DummyChipB {
        fn new() -> Rc<RefCell<Self>> {
            Rc::new(RefCell::new(Self {
                pins: [In::new(1), In::new(2)],
            }))
        }
    }
    impl Connect for DummyChipB {
        fn connect(&mut self, bus: Rc<RefCell<Bus>>) {
            for p in &mut self.pins {
                p.connect(bus.clone());
            }
        }
        fn get_name(&self, id: usize) -> String {
            format!("IN{}", id)
        }
    }
    impl Component for DummyChipB {
        fn eval(&mut self) -> Delay {
            Delay::no_delay()
        }
    }

    #[test]
    fn kicad_schematic_and_netlist_dedup_and_nc_test() {
        let mut board = Board::new();
        let a = DummyChipA::new();
        let b = DummyChipB::new();

        let sa = board.socket(3);
        let sb = board.socket(2);
        // Intentionally leave pin 1 & 2 unnamed on socket so both inherit "DUP" default pin name,
        // and leave pin 3 of DummyChipA unconnected.
        sa.pin(1).connect(&sb.pin(1));
        sa.pin(2).connect(&sb.pin(2));

        let mut wb = board.wire();
        wb.plug(a).into(sa);
        wb.plug(b).into(sb);
        let cb = wb.complete();

        let opts = KicadExportOptions {
            title: String::from("Test Board"),
            ..Default::default()
        };
        let sch = cb.export_kicad_schematic("test_board", &opts);
        let net = cb.export_kicad_netlist("test_board", &opts);

        assert_eq!(check_sexpr_balanced(&sch), Ok(1));
        assert_eq!(check_sexpr_balanced(&net), Ok(1));

        assert!(sch.contains("(kicad_sch"));
        assert!(sch.contains("(version 20231120)"));
        assert!(sch.contains("(lib_symbols"));
        assert!(sch.contains("(symbol \"caemu:DummyChipA\""));
        assert!(sch.contains("(symbol \"caemu:DummyChipB\""));
        assert!(sch.contains("(no_connect (at "));
        assert!(sch.contains("(instances\n      (project \"test_board\""));
        assert!(sch.contains("(sheet_instances"));

        // Distinct wires that both default to "DUP" must produce distinct net names
        assert!(net.contains("(name \"DUP\")"));
        let dup_wire_count = net.matches("(net (code ").count();
        assert_eq!(dup_wire_count, 2);

        // Verify project bundle write to temp directory
        let out_dir = std::env::temp_dir().join("caemu_kicad_unit_test");
        let _ = fs::remove_dir_all(&out_dir);
        let paths = cb
            .export_kicad_project(&out_dir, "test_board", &opts)
            .unwrap();
        assert_eq!(paths.component_count, 2);
        assert_eq!(paths.net_count, 2);
        assert!(paths.project_file.exists());
        assert!(paths.schematic_file.exists());
        assert!(paths.netlist_file.exists());
        assert!(paths.symbol_lib_file.exists());
        assert!(paths.sym_lib_table_file.exists());
        let sym_lib = fs::read_to_string(&paths.symbol_lib_file).unwrap();
        let sym_tbl = fs::read_to_string(&paths.sym_lib_table_file).unwrap();
        assert_eq!(check_sexpr_balanced(&sym_lib), Ok(1));
        assert_eq!(check_sexpr_balanced(&sym_tbl), Ok(1));
        let pro_content = fs::read_to_string(&paths.project_file).unwrap();
        assert!(pro_content.contains("\"test_board.kicad_pro\""));
        let _ = fs::remove_dir_all(&out_dir);

        // Verify custom DIP footprint generation for non-standard pin counts (e.g. 15 pins -> caemu:DIP-15_W7.62mm)
        let custom_mod = generate_custom_dip_kicad_mod("DIP-15_W7.62mm", 15, 7.62);
        assert_eq!(check_sexpr_balanced(&custom_mod), Ok(1));
        for p in 1..=15 {
            assert!(custom_mod.contains(&format!("(pad \"{}\"", p)));
        }
        assert!(!custom_mod.contains("(pad \"16\""));
    }
}
