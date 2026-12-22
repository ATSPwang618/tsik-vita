use super::test_backend::{Control, Event};
use super::*;

#[path = "../../knife/src/game/stage_prefix.rs"]
mod stage_prefix;
#[path = "../../knife/src/game/group_cache.rs"]
mod group_cache;
#[path = "../../knife/src/game/group_batch.rs"]
mod group_batch;
#[path = "../../knife/src/game/text_cache.rs"]
mod text_cache;
#[path = "../../knife/src/game/ui_pass_cache.rs"]
mod ui_pass_cache;
#[path = "../../knife/src/game/producer_reuse.rs"]
mod producer_reuse;

/// Bytes one scene target occupies after the 256 KiB CDRAM granule, in either variant.
fn scene_bytes() -> usize {
    let pixels = RENDER_W as usize * RENDER_H as usize * 4;
    pixels.div_ceil(256 * 1024) * (256 * 1024)
}

#[test]
fn plain_material_specializations_route_add_dodge_and_overlay_sources() {
    let _options = OptimizationScope::set(
        knife_perf::optimizations::PS_FETCH | knife_perf::optimizations::PS_PLAIN_MATERIAL);
    let (mut r, control) = setup();
    let target = r.create_target(8, 8, "plain material target");
    for (shade, op, expected) in [
        (Shade::Sprite, PsOp::Add, EffectShader::PsFetch1),
        (Shade::Fill, PsOp::Add, EffectShader::PsFetch1),
        (Shade::NoAlpha, PsOp::Add, EffectShader::PsFetch1),
        (Shade::Sprite, PsOp::Dodge, EffectShader::PsFetch6),
        (Shade::Fill, PsOp::Dodge, EffectShader::PsFetch6),
        (Shade::NoAlpha, PsOp::Dodge, EffectShader::PsFetch6),
        (Shade::Fill, PsOp::Overlay, EffectShader::PsFetch13),
        (Shade::NoAlpha, PsOp::Overlay, EffectShader::PsFetch13),
    ] {
        let mut q = Quad { shade, blend: Blend::Ps(op),
            ..Quad::rect(r.white.clone(), [0., 0., 8., 8.], [0.6, 0.7, 0.8, 0.5]) };
        q.clip = Some([[1., 1.], [7., 1.], [7., 7.], [1., 7.]]);
        assert!(plain_material_ps_source(&q));
        control.borrow_mut().shader_capabilities = (1u64 << 17) | (1u64 << 21)
            | (1u64 << expected as u32);
        control.borrow_mut().events.clear();
        let mut enc = r.encoder();
        r.try_draw(&mut enc, &target, None, &[q]).unwrap();
        r.try_present(enc, &target).unwrap();
        let trace = control.borrow();
        let draw = trace.events.iter().find_map(|event| match event {
            Event::Draw { shader, .. } => Some(*shader), _ => None,
        }).unwrap();
        assert_eq!(draw, expected);
        assert!(!trace.events.iter().any(|event| matches!(event, Event::Copy { .. })));
    }
}

#[test]
fn plain_material_specializations_fallback_to_generic_then_snapshot() {
    let _options = OptimizationScope::set(
        knife_perf::optimizations::PS_FETCH | knife_perf::optimizations::PS_PLAIN_MATERIAL);
    let (mut r, control) = setup();
    let target = r.create_target(4, 4, "plain material fallback");
    let q = Quad { blend: Blend::Ps(PsOp::Add),
        ..Quad::rect(r.white.clone(), [0., 0., 4., 4.], [1.; 4]) };
    for (capabilities, expected, snapshot) in [
        (1u64 << 17, EffectShader::PsFetch, false),
        (0, EffectShader::Ps, true),
    ] {
        control.borrow_mut().shader_capabilities = capabilities;
        control.borrow_mut().events.clear();
        let mut enc = r.encoder();
        r.try_draw(&mut enc, &target, None, &[q.clone()]).unwrap();
        r.try_present(enc, &target).unwrap();
        let trace = control.borrow();
        assert!(trace.events.iter().any(|event| matches!(event,
            Event::Draw { shader, .. } if *shader == expected)));
        assert_eq!(trace.events.iter().filter(|event| matches!(event, Event::Copy { .. })).count(),
            usize::from(snapshot));
    }
}

#[test]
fn plain_material_requires_zero_effect_inputs_but_allows_geometry_clip() {
    let (r, _) = setup();
    let original = Quad::rect(r.white.clone(), [0., 0., 1., 1.], [1.; 4]);
    assert!(plain_material_ps_source(&original));
    let mut clipped = original.clone();
    clipped.clip = Some([[0., 0.], [1., 0.], [1., 1.], [0., 1.]]);
    assert!(plain_material_ps_source(&clipped));
    for shade in [Shade::Text, Shade::RimText, Shade::Mono, Shade::Nega] {
        let mut q = original.clone(); q.shade = shade;
        assert!(!plain_material_ps_source(&q));
    }
    let mut q = original.clone(); q.masked = true; assert!(!plain_material_ps_source(&q));
    let mut q = original.clone(); q.rule = Some(RuleMask::new(r.white.clone(), 0.5));
    assert!(!plain_material_ps_source(&q));
    let mut q = original.clone(); q.haze[0][0] = 0.1; assert!(!plain_material_ps_source(&q));
    let mut q = original; q.soft = Some(SoftClip { inner: [0.; 4], pivot: [0.; 2],
        rot: 0., radius: 1., row: 0, texels: 4, fill: 0. });
    assert!(!plain_material_ps_source(&q));
}

fn setup() -> (Renderer, Control) {
    let gxm = Gxm::new().unwrap();
    let control = gxm.control.clone();
    let renderer = Renderer::new_with_gxm(gxm).unwrap();
    control.borrow_mut().events.clear();
    (renderer, control)
}

fn decode_deferred_test(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>, bool)> {
    ensure!(bytes.len() == 2 && bytes[0] != 0, "invalid test encoded image");
    let size = u32::from(bytes[0]);
    Ok((size, size, vec![bytes[1]; (size * size * 4) as usize], true))
}

fn submit_deferred(r: &mut Renderer, canvas: &RenderTarget, textures: &[TexRef]) -> Result<()> {
    let quads = textures.iter().map(|t| Quad::rect(t.clone(), [0.0, 0.0, 2.0, 2.0], [1.0; 4])).collect::<Vec<_>>();
    let mut encoder = r.encoder();
    r.try_draw(&mut encoder, canvas, None, &quads)?;
    r.try_present(encoder, canvas)
}

fn gxt_fixture([width, height]: [u16; 2], format: u32) -> Vec<u8> {
    let backing = u32::from(width).next_power_of_two().max(4)
        * u32::from(height).next_power_of_two().max(4);
    let blocks = if format == 0x8500_0000 { backing / 2 } else { backing } as usize;
    let stored = (blocks + 15) & !15;
    let mut bytes = vec![0u8; 64 + stored];
    for (at, value) in [(0, 0x0054_5847u32), (4, 0x1000_0003), (8, 1),
        (12, 64), (16, stored as u32), (32, 64), (36, stored as u32),
        (40, u32::MAX), (48, 0xa000_0000), (52, format)]
    {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes[56..58].copy_from_slice(&width.to_le_bytes());
    bytes[58..60].copy_from_slice(&height.to_le_bytes());
    bytes[60] = 1;
    bytes[64..64 + blocks].fill(0x5a);
    bytes
}

fn extract_test_gxt(bytes: &[u8]) -> Result<DeferredGxt<'_>> {
    ensure!(bytes.len() >= 64, "short test GXT");
    let width = u32::from(u16::from_le_bytes(bytes[56..58].try_into()?));
    let height = u32::from(u16::from_le_bytes(bytes[58..60].try_into()?));
    Ok(DeferredGxt { logical: [width * 2, height * 2], physical: [width, height], file: bytes })
}

fn defer_test_gxt(r: &Renderer, bytes: &[u8], load: Rc<dyn Fn() -> Result<Vec<u8>>>) -> Result<TexRef> {
    let view = extract_test_gxt(bytes)?;
    r.defer_gxt_altered_reload(view.logical, view.physical, bytes, "gxt-test", load, extract_test_gxt)
}

// Exercise the actual shipped atlas table, including inactive settings/gallery
// pages. One rejected member makes Assets::ui_textures reject its entire atlas.
#[allow(dead_code)]
mod tsukihime_pack {
    use super::IndexedGxtMetadata;
    pub struct Member {
        pub name: &'static str, pub offset: usize, pub len: usize,
        pub logical: [u32; 2], pub physical: [u32; 2], pub encoding: u32,
        pub gxt: Option<IndexedGxtMetadata>,
    }
    pub struct Atlas {
        pub index: usize, pub entry: &'static str, pub offset: u64,
        pub stored_sectors: u16, pub unpacked_sectors: u16, pub decoded_bytes: usize,
        pub direct: bool,
        pub members: &'static [Member],
    }
    include!("../../knife/data/vita_atlas_index_tsukihime_540p.rs");
}

#[test]
fn every_shipped_tsukihime_ui_atlas_registers_all_members() {
    let (r, control) = setup();
    let mut failures = Vec::new();
    let mut members = 0;
    for atlas in tsukihime_pack::ATLASES {
        let mut textures = Vec::new();
        for member in atlas.members {
            let load = Rc::new(|| panic!("metadata registration must not read atlas pixels"));
            let result = if let Some(metadata) = member.gxt {
                r.defer_gxt_indexed(member.logical, member.physical, member.len, metadata,
                    member.name, load, extract_test_gxt)
            } else {
                r.defer_altered_shared(member.logical, member.physical, member.len,
                    member.name, load, Rc::new(|_| unreachable!("no pixel decode at registration")))
            };
            match result {
                Ok(tex) => {
                    assert_eq!([tex.width, tex.height], member.logical);
                    assert_eq!(tex.physical_size(), member.physical);
                    textures.push(tex);
                }
                Err(error) => failures.push(format!("{} / {} {:?}: {error:#}",
                    atlas.entry, member.name, member.physical)),
            }
            members += 1;
        }
        assert_eq!(r.device.encoded_bytes.get(), 0, "metadata must retain no pixels");
    }
    assert!(members > 400, "cover the complete production UI inventory");
    assert!(control.borrow().events.is_empty(), "registration must not allocate GPU textures");
    assert!(failures.is_empty(), "UI atlas registration failures:\n{}", failures.join("\n"));
}

#[test]
fn overscan_gxt_upload_preserves_layout_and_existing_pixel_budget() {
    let (mut r, control) = setup();
    let canvas = r.create_target(1920, 1080, "overscan-test");
    // Exact title/menu sizes plus a tall portrait. Exercise the unindexed route
    // too, so disabling shared-atlas cannot bring the same rejection back.
    for physical in [[1335, 633], [1040, 832], [574, 1806]] {
        let bytes = gxt_fixture(physical, 0x8700_0000);
        let tex = defer_test_gxt(&r, &bytes, {
            let copy = bytes.clone(); Rc::new(move || Ok(copy.clone()))
        }).expect("native GXT within existing decoded pixel budget");
        assert_eq!([tex.width, tex.height], physical.map(|v| u32::from(v) * 2));
        assert_eq!(tex.physical_size(), physical.map(u32::from));
        submit_deferred(&mut r, &canvas, &[tex]).unwrap();
    }
    assert_eq!(control.borrow().events.iter()
        .filter(|e| matches!(e, Event::CreateCompressed { .. })).count(), 3);
    for physical in [[1440, 1080], [2049, 4]] {
        let bytes = gxt_fixture(physical, 0x8500_0000);
        assert!(defer_test_gxt(&r, &bytes, Rc::new(|| unreachable!())).is_err(),
            "must retain the existing CPU pixel and GPU axis limits: {physical:?}");
    }
    assert!(r.defer_altered_shared([1024, 512], [1024, 512], 16, "too-wide-png",
        Rc::new(|| unreachable!()), Rc::new(|_| unreachable!())).is_err(),
        "PNG/JPEG decoder dimensions must keep their original bounds");
}

#[test]
fn overscan_gxt_keeps_logical_layout_and_the_existing_pixel_budget() {
    let (mut r, control) = setup();
    let canvas = r.create_target(1920, 1080, "overscan-canvas");
    for physical in [[1314, 788], [860, 1204], [1502, 688]] {
        let bytes = gxt_fixture(physical, 0x8700_0000);
        let tex = defer_test_gxt(&r, &bytes, {
            let copy = bytes.clone(); Rc::new(move || Ok(copy.clone()))
        }).expect("pan/zoom art within the existing decoded pixel budget");
        assert_eq!([tex.width, tex.height], [u32::from(physical[0]) * 2, u32::from(physical[1]) * 2]);
        assert_eq!(tex.physical_size(), physical.map(u32::from));
        submit_deferred(&mut r, &canvas, &[tex]).unwrap();
    }
    let events = &control.borrow().events;
    assert_eq!(events.iter().filter(|e| matches!(e, Event::CreateCompressed { .. })).count(), 3);
    assert!(!events.iter().any(|e| matches!(e, Event::Draw { shader: EffectShader::Alter, .. })),
        "native encoded art uploads compressed blocks without an Alter target");
    let excessive = gxt_fixture([1440, 1080], 0x8500_0000);
    assert!(defer_test_gxt(&r, &excessive, Rc::new(|| unreachable!())).is_err(),
        "changing the aspect boundary must not increase the decoded pixel budget");
}

#[test]
fn cache_admission_avoids_registry_walks_without_pressure_and_sorts_only_missing_images() {
    let (mut r, _) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let bytes = gxt_fixture([4, 4], 0x8500_0000);
    let make = || defer_test_gxt(&r, &bytes, {
        let bytes = bytes.clone(); Rc::new(move || Ok(bytes.clone()))
    }).unwrap();
    let a = make();
    let b = make();
    let c = make();
    submit_deferred(&mut r, &canvas, &[a.clone(), b.clone()]).unwrap();
    assert_eq!(r.device.resident_deferred_bytes.get(), 2 * CDRAM_GRANULE);
    assert_eq!(r.device.admission_scans.get(), 0, "available headroom needs no victim registry");
    assert_eq!(r.device.preparation_sorts.get(), 1);
    for _ in 0..8 {
        submit_deferred(&mut r, &canvas, &[a.clone(), b.clone()]).unwrap();
    }
    submit_deferred(&mut r, &canvas, &[a.clone(), b.clone(), c.clone()]).unwrap();
    let spare = r.try_create_target(2, 2, "spare target").unwrap();
    assert_eq!(r.device.preparation_sorts.get(), 1, "resident images and a single miss need no sort");
    assert_eq!(r.device.admission_scans.get(), 0);
    assert_eq!(r.device.resident_deferred_bytes.get(), 3 * CDRAM_GRANULE);
    // The same bookkeeping must still enforce LRU and the cache cap under pressure.
    r.device.deferred_budget.set(3 * CDRAM_GRANULE);
    let d = defer_test_gxt(&r, &bytes, { let bytes = bytes.clone(); Rc::new(move || Ok(bytes.clone())) }).unwrap();
    submit_deferred(&mut r, &canvas, &[a.clone(), c.clone(), d.clone()]).unwrap();
    assert_eq!(r.device.admission_scans.get(), 1);
    assert!(a.native.resident_id().is_ok() && c.native.resident_id().is_ok());
    assert!(b.native.resident_id().is_err(), "only the unpinned atlas can be reclaimed");
    drop((a, b, c, d, spare));
    assert_eq!(r.device.resident_deferred_bytes.get(), 0);
}

#[test]
fn transition_capture_is_pinned_by_commands_and_retires_before_the_next_frame() {
    let (mut r, control) = setup();
    let scene = r.create_scene_target(CANVAS_W, CANVAS_H, "scene");
    let canvas = r.create_scene_target(CANVAS_W, CANVAS_H, "canvas");
    let baseline = r.device.call(|g| g.available_cdram()).unwrap();
    let old = r.create_scene_target(CANVAS_W, CANVAS_H, "old frame");
    let id = old.tex.native.resident_id().unwrap().0;
    let charge = baseline - r.device.call(|g| g.available_cdram()).unwrap();
    assert_eq!(charge, scene_bytes(), "the scene target is charged at its physical size");
    let mut encoder = r.encoder();
    r.copy_target(&mut encoder, &scene, &old);
    r.transition(&mut encoder, &canvas, &old.tex, &scene.tex, None, 0.5, 64.0);
    drop(old);
    assert!(!control.borrow().events.iter().any(|e| matches!(e, Event::Destroy(v) if *v == id)));
    assert_eq!(r.device.call(|g| g.available_cdram()).unwrap(), baseline - charge);
    r.try_present(encoder, &canvas).unwrap();
    let trace = control.borrow();
    let copy = trace.events.iter().position(|e| matches!(e, Event::Copy { dst, .. } if *dst == id)).unwrap();
    let draw = trace.events.iter().position(|e| matches!(e,
        Event::Draw { shader: EffectShader::Transition, textures, .. } if textures.contains(&Some(id)))).unwrap();
    let destroy = trace.events.iter().position(|e| matches!(e, Event::Destroy(v) if *v == id)).unwrap();
    assert!(copy < draw && draw < destroy);
    assert_eq!(trace.events.iter().filter(|e| matches!(e, Event::Destroy(v) if *v == id)).count(), 1);
    drop(trace);
    assert_eq!(r.device.call(|g| g.available_cdram()).unwrap(), baseline);
    control.borrow_mut().events.clear();
    // Ordinary scene frames need no old surface. A later FADS creates and
    // copies a new snapshot before sampling it; it cannot reuse retired pixels.
    let mut ordinary = r.encoder();
    r.copy_target(&mut ordinary, &scene, &canvas);
    r.try_present(ordinary, &canvas).unwrap();
    assert!(!control.borrow().events.iter().any(|e| matches!(e, Event::Create { .. })));
    let next = r.create_scene_target(CANVAS_W, CANVAS_H, "next capture");
    assert_ne!(next.tex.native.resident_id().unwrap().0, id);
    let mut encoder = r.encoder();
    r.copy_target(&mut encoder, &scene, &next);
    r.transition(&mut encoder, &canvas, &next.tex, &scene.tex, None, 0.0, 64.0);
    r.try_present(encoder, &canvas).unwrap();
    drop(next);
    assert_eq!(r.device.call(|g| g.available_cdram()).unwrap(), baseline);
}

#[test]
fn recorded_scratch_copy_retires_after_sampling_without_releasing_persistent_surfaces() {
    let (mut r, control) = setup();
    let canvas = r.create_scene_target(CANVAS_W, CANVAS_H, "canvas");
    let pixel = r.create_scene_target(CANVAS_W, CANVAS_H, "group pixel");
    let mask = r.create_scene_target(CANVAS_W, CANVAS_H, "group mask");
    let baseline = r.device.call(|g| g.available_cdram()).unwrap();
    let scratch = r.create_scene_target(CANVAS_W, CANVAS_H, "group composite");
    let scratch_id = scratch.tex.native.resident_id().unwrap().0;
    let pixel_id = pixel.tex.native.resident_id().unwrap().0;
    let mask_id = mask.tex.native.resident_id().unwrap().0;
    let full = [0.0, 0.0, CANVAS_W as f32, CANVAS_H as f32];
    let mut enc = r.encoder();
    r.copy_target(&mut enc, &pixel, &scratch);
    r.draw(&mut enc, &scratch, None, &[
        Quad { blend: Blend::MaskAlpha, ..Quad::rect(mask.tex.clone(), full, [1.0; 4]) },
    ]);
    r.draw(&mut enc, &canvas, Some([0.0; 4]), &[
        Quad::rect(scratch.tex.clone(), full, [1.0; 4]),
    ]);
    drop(scratch);
    assert!(!control.borrow().events.iter().any(|e| matches!(e, Event::Destroy(id) if *id == scratch_id)));
    r.try_present(enc, &canvas).unwrap();
    let trace = control.borrow();
    let copy = trace.events.iter().position(|e| matches!(e, Event::Copy { src, dst }
        if *src == pixel_id && *dst == scratch_id)).unwrap();
    let masked = trace.events.iter().position(|e| matches!(e, Event::Draw { blend: EffectBlend::MaskAlpha, textures, .. }
        if textures.contains(&Some(mask_id)))).unwrap();
    let sampled = trace.events.iter().position(|e| matches!(e, Event::Draw { textures, .. }
        if textures.contains(&Some(scratch_id)))).unwrap();
    let retired = trace.events.iter().position(|e| matches!(e, Event::Destroy(id) if *id == scratch_id)).unwrap();
    assert!(copy < masked && masked < sampled && sampled < retired);
    assert!(!trace.events.iter().any(|e| matches!(e, Event::Destroy(id) if [pixel_id, mask_id].contains(id))));
    drop(trace);
    assert_eq!(r.device.call(|g| g.available_cdram()).unwrap(), baseline);
    // A later composite must first copy persistent pixels into a fresh scratch.
    let next = r.create_scene_target(CANVAS_W, CANVAS_H, "group composite");
    let next_id = next.tex.native.resident_id().unwrap().0;
    assert_ne!(next_id, scratch_id);
    let mut enc = r.encoder();
    r.copy_target(&mut enc, &pixel, &next);
    r.draw(&mut enc, &canvas, None, &[Quad::rect(next.tex.clone(), full, [1.0; 4])]);
    r.try_present(enc, &canvas).unwrap();
    drop(next);
    assert_eq!(r.device.call(|g| g.available_cdram()).unwrap(), baseline);
}

#[test]
fn scene_scratch_preserves_snapshot_and_orders_group_reads_before_scene_rebuild() {
    let (mut r, control) = setup();
    let [stage, scene, old, canvas, pixel, mask] =
        ["stage", "scene", "old", "canvas", "pixel", "mask"]
            .map(|name| r.create_scene_target(CANVAS_W, CANVAS_H, name));
    let ids = [&stage, &scene, &old, &canvas, &pixel, &mask]
        .map(|t| t.tex.native.resident_id().unwrap().0);
    let headroom = r.device.call(|g| g.available_cdram()).unwrap();
    control.borrow_mut().events.clear();
    let mut enc = r.encoder();
    r.copy_target(&mut enc, &scene, &old);
    for alpha in [0.37, 1.0] {
        r.try_group_composite_via_scratch(&mut enc, &stage, &pixel, &mask,
            &scene, Blend::Alpha, alpha).unwrap();
    }
    r.copy_target(&mut enc, &stage, &scene);
    r.transition(&mut enc, &canvas, &old.tex, &scene.tex, None, 0.5, 64.0);
    r.try_present(enc, &canvas).unwrap();
    assert_eq!(r.device.call(|g| g.available_cdram()).unwrap(), headroom);
    let trace = control.borrow();
    assert!(!trace.events.iter().any(|e| matches!(e, Event::Create { .. } | Event::Destroy(_))));
    let copies: Vec<_> = trace.events.iter().enumerate().filter_map(|(i, e)| match e {
        Event::Copy { src, dst } => Some((i, *src, *dst)), _ => None,
    }).collect();
    assert_eq!(copies.iter().map(|&(_, a, b)| (a,b)).collect::<Vec<_>>(),
        [(ids[1], ids[2]), (ids[4], ids[1]), (ids[4], ids[1]), (ids[0], ids[1])]);
    for index in 0..2 {
        let start = copies[index + 1].0;
        let end = copies[index + 2].0;
        let mut active = None;
        let draws: Vec<_> = trace.events[start + 1..end].iter().filter_map(|e| match e {
            Event::Begin { id, .. } => { active = Some(*id); None },
            Event::End => { active = None; None },
            Event::Draw { shader, blend, textures, vertices, .. } =>
                Some((active.unwrap(), *shader, *blend, textures[0], vertices[0].color[3])),
            _ => None,
        }).collect();
        assert_eq!(draws, [
            (ids[1], EffectShader::Sprite, EffectBlend::MaskAlpha,
                Some(ids[5]), 1.0),
            (ids[0], EffectShader::Sprite, EffectBlend::Alpha,
                Some(ids[1]), [0.37, 1.0][index]),
        ]);
    }
    let last_copy = copies.last().unwrap().0;
    assert!(trace.events[last_copy + 1..].iter().any(|e| matches!(e,
        Event::Draw { shader: EffectShader::Transition, textures, .. }
        if textures[..2] == [Some(ids[2]), Some(ids[1])])));
}

#[test]
fn scratch_group_rejects_aliases_and_bad_layout_before_recording_commands() {
    let (mut r, control) = setup();
    let [target, pixel, mask, scratch] = ["target", "pixel", "mask", "scratch"]
        .map(|name| r.create_scene_target(CANVAS_W, CANVAS_H, name));
    let bad = r.create_target(4, 4, "wrong size");
    control.borrow_mut().events.clear();
    for (px, mk, tmp, alpha) in [(&pixel, &mask, &target, 1.0),
        (&pixel, &mask, &pixel, 1.0), (&pixel, &mask, &mask, 1.0),
        (&target, &mask, &scratch, 1.0), (&pixel, &target, &scratch, 1.0),
        (&pixel, &mask, &bad, 1.0), (&pixel, &mask, &scratch, f32::NAN)]
    {
        let mut enc = r.encoder();
        assert!(r.try_group_composite_via_scratch(&mut enc, &target, px, mk, tmp,
            Blend::Alpha, alpha).is_err());
        assert!(enc.commands.is_empty());
    }
    assert!(control.borrow().events.is_empty());
}

#[test]
fn fused_group_composite_records_one_draw_without_scratch_or_copy_for_native_blends() {
    let (mut r, control) = setup();
    let canvas = r.create_scene_target(CANVAS_W, CANVAS_H, "canvas");
    let pixel = r.create_scene_target(CANVAS_W, CANVAS_H, "group pixel");
    let mask = r.create_scene_target(CANVAS_W, CANVAS_H, "group mask");
    let pixel_id = pixel.tex.native.resident_id().unwrap().0;
    let mask_id = mask.tex.native.resident_id().unwrap().0;
    let headroom = r.device.call(|g| g.available_cdram()).unwrap();
    control.borrow_mut().events.clear();
    for blend in [Blend::Alpha, Blend::Add, Blend::Sub, Blend::Multiply, Blend::Screen,
        Blend::Opaque, Blend::Over, Blend::Footprint, Blend::MaskAlpha]
    {
        let mut enc = r.encoder();
        r.try_group_composite(&mut enc, &canvas, &pixel, &mask, blend, 0.37).unwrap();
        assert_eq!(enc.commands.len(), 2, "Begin+Draw stays open until present");
        assert_eq!(r.device.call(|g| g.available_cdram()).unwrap(), headroom);
        r.try_present(enc, &canvas).unwrap();
    }
    let trace = control.borrow();
    assert!(!trace.events.iter().any(|e| matches!(e, Event::Create { .. } | Event::Copy { .. })));
    let draws: Vec<_> = trace.events.iter().filter_map(|e| match e {
        Event::Draw { shader: EffectShader::GroupComposite, textures, vertices, blend, .. } => {
            assert_eq!(textures[..2], [Some(pixel_id), Some(mask_id)]);
            assert!(vertices.iter().all(|v| v.color == [1., 1., 1., 0.37]));
            Some(blend)
        },
        _ => None,
    }).collect();
    assert_eq!(draws.len(), 9);
}

#[test]
fn fused_ps_group_uses_only_the_existing_per_draw_backdrop_and_keeps_the_mask_separate() {
    let (mut r, control) = setup();
    let canvas = r.create_scene_target(CANVAS_W, CANVAS_H, "canvas");
    let pixel = r.create_scene_target(CANVAS_W, CANVAS_H, "group pixel");
    let mask = r.create_scene_target(CANVAS_W, CANVAS_H, "group mask");
    let ids = [&canvas, &pixel, &mask].map(|t| t.tex.native.resident_id().unwrap().0);
    let headroom = r.device.call(|g| g.available_cdram()).unwrap();
    control.borrow_mut().events.clear();
    let mut enc = r.encoder();
    for op in [PsOp::Add, PsOp::Darken, PsOp::Lighten, PsOp::LinearBurn, PsOp::Burn,
        PsOp::Dodge, PsOp::DodgeAlpha, PsOp::Difference, PsOp::DifferenceAlpha,
        PsOp::Exclusion, PsOp::HardLight, PsOp::HardLightEx, PsOp::Overlay,
        PsOp::SoftLight, PsOp::Sub, PsOp::AddNoAlpha, PsOp::SubNoAlpha,
        PsOp::NoAlpha, PsOp::Normal, PsOp::DarkenColorAlpha, PsOp::LightenColorAlpha,
        PsOp::ScreenColorAlpha, PsOp::MultiplyDst, PsOp::Copy]
    {
        r.try_group_composite(&mut enc, &canvas, &pixel, &mask, Blend::Ps(op), 0.37).unwrap();
    }
    assert_eq!(enc.commands.len(), 24 * 4 - 1, "only following copies close the previous pass");
    assert_eq!(headroom - r.device.call(|g| g.available_cdram()).unwrap(), scene_bytes());
    r.try_present(enc, &canvas).unwrap();
    let trace = control.borrow();
    let backdrop: Vec<_> = trace.events.iter().filter_map(|e| match e {
        Event::Create { id, target: true, .. } => Some(*id), _ => None,
    }).collect();
    assert_eq!(backdrop.len(), 1, "one reusable backdrop, no group scratch");
    let bd = backdrop[0];
    assert_eq!(trace.events.iter().filter(|e| matches!(e, Event::Copy { src, dst }
        if *src == ids[0] && *dst == bd)).count(), 24);
    let mut seen = 0;
    for e in &trace.events {
        if let Event::Draw { shader: EffectShader::Ps, textures, params, blend, .. } = e {
            seen += 1;
            assert_eq!(textures[..3], [Some(ids[1]), Some(bd), Some(ids[2])]);
            assert_eq!(*blend, EffectBlend::Opaque);
            assert_eq!(*params, [seen as f32, 0., RENDER_W as f32, RENDER_H as f32, -1., 0., 0., 1.]);
        }
    }
    assert_eq!(seen, 24);
}

#[test]
fn fused_group_rejects_invalid_ownership_layout_and_feedback_before_any_allocation() {
    let (mut r, control) = setup();
    let (mut other, _) = setup();
    let target = r.create_scene_target(CANVAS_W, CANVAS_H, "target");
    let pixel = r.create_scene_target(CANVAS_W, CANVAS_H, "pixel");
    let mask = r.create_scene_target(CANVAS_W, CANVAS_H, "mask");
    let wrong_physical = r.create_target(CANVAS_W, CANVAS_H, "wrong physical");
    let wrong_logical = r.create_target(RENDER_W, RENDER_H, "wrong logical");
    let foreign = other.create_scene_target(CANVAS_W, CANVAS_H, "foreign");
    control.borrow_mut().events.clear();
    for (dst, px, mk, alpha) in [(&target,&pixel,&mask,f32::NAN),
        (&target,&pixel,&mask,f32::INFINITY), (&foreign,&pixel,&mask,1.),
        (&target,&foreign,&mask,1.), (&target,&pixel,&foreign,1.),
        (&target,&wrong_physical,&mask,1.), (&target,&pixel,&wrong_logical,1.),
        (&target,&target,&mask,1.), (&target,&pixel,&target,1.)]
    {
        let mut enc = r.encoder();
        assert!(r.try_group_composite(&mut enc, dst, px, mk, Blend::Ps(PsOp::Normal), alpha).is_err());
        assert!(enc.commands.is_empty());
    }
    let mut foreign_encoder = other.encoder();
    assert!(r.try_group_composite(&mut foreign_encoder, &target, &pixel, &mask,
        Blend::Ps(PsOp::Normal), 1.).is_err());
    assert!(control.borrow().events.is_empty());
}

#[test]
fn baked_ui_cache_does_not_consume_one_render_target_per_image() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let baseline = r.device.call(|g| Ok(g.live_render_targets())).unwrap();
    // Immutable decoded images require no extra render-target attachment.
    control.borrow_mut().render_target_limit = Some(baseline);
    let images = (0..96).map(|i| r.defer_altered([2, 2], [2, 2],
        Arc::from([2, i as u8]), &format!("ui-{i}"), decode_deferred_test).unwrap()).collect::<Vec<_>>();
    submit_deferred(&mut r, &canvas, &images).unwrap();
    assert!(images.iter().all(|image| image.native.resident_id().is_ok()));
    assert_eq!(r.device.resident_deferred_bytes.get(), images.len() * CDRAM_GRANULE);
    assert_eq!(r.device.call(|g| Ok(g.live_render_targets())).unwrap(), baseline);
    let trace = control.borrow();
    let mut sealed = 0;
    for (i, event) in trace.events.iter().enumerate() {
        if let Event::Seal(id) = event {
            sealed += 1;
            assert!(matches!(trace.events[i - 1], Event::End), "finish the pass before attachment release");
            assert!(images.iter().any(|image| image.native.resident_id().unwrap().0 == *id));
        }
    }
    assert_eq!(sealed, 0, "native uploads never attach a framebuffer");
    drop(trace);
    let before = control.borrow().events.len();
    submit_deferred(&mut r, &canvas, &images).unwrap();
    assert!(!control.borrow().events[before..].iter().any(|event|
        matches!(event, Event::Create { .. } | Event::Draw { shader: EffectShader::Alter, .. })));
}

#[test]
fn native_image_cache_needs_no_attachment_or_seal_operation() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let baseline = r.device.call(|g| Ok(g.live_render_targets())).unwrap();
    let image = r.defer_altered([2, 2], [2, 2], Arc::from([2, 73]), "native-source", decode_deferred_test).unwrap();
    control.borrow_mut().render_target_limit = Some(baseline);
    control.borrow_mut().fail_next_seal = true;
    control.borrow_mut().events.clear();
    submit_deferred(&mut r, &canvas, &[image.clone()]).unwrap();
    assert!(image.native.resident_id().is_ok());
    assert_eq!(r.device.resident_deferred_bytes.get(), CDRAM_GRANULE);
    assert_eq!(r.device.call(|g| Ok(g.live_render_targets())).unwrap(), baseline);
    let trace = control.borrow();
    assert!(trace.fail_next_seal, "unrelated seal injection remains unused");
    assert_eq!(trace.events.iter().filter(|e| matches!(e, Event::Create { srgb: false, target: false, .. })).count(), 1);
    assert!(!trace.events.iter().any(|e| matches!(e, Event::Seal(_) | Event::Draw { shader: EffectShader::Alter, .. })));
}

#[test]
fn deferred_resident_charge_lasts_until_the_final_encoder_reference_is_released() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let texture = r.defer_altered([2, 2], [2, 2], Arc::from([2, 73]), "retained", decode_deferred_test).unwrap();
    submit_deferred(&mut r, &canvas, &[texture.clone()]).unwrap();
    let id = texture.native.resident_id().unwrap().0;
    let mut pending = r.encoder();
    r.try_draw(&mut pending, &canvas, None,
        &[Quad::rect(texture.clone(), [0.0, 0.0, 2.0, 2.0], [1.0; 4])]).unwrap();
    drop(texture);
    assert_eq!(r.device.resident_deferred_bytes.get(), CDRAM_GRANULE);
    drop(pending);
    assert_eq!(r.device.resident_deferred_bytes.get(), 0);
    assert_eq!(control.borrow().events.iter().filter(|e| matches!(e, Event::Destroy(v) if *v == id)).count(), 1);
}

#[test]
fn failed_upload_keeps_zero_charge_but_failed_game_draw_keeps_the_uploaded_owner() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let bytes = gxt_fixture([4, 4], 0x8500_0000);
    let compressed = defer_test_gxt(&r, &bytes, { let b = bytes.clone(); Rc::new(move || Ok(b.clone())) }).unwrap();
    control.borrow_mut().fail_next_compressed_create = true;
    assert!(submit_deferred(&mut r, &canvas, &[compressed.clone()]).is_err());
    assert_eq!(r.device.resident_deferred_bytes.get(), 0);
    let rgba = r.defer_altered([2, 2], [2, 2], Arc::from([2, 12]), "failed-bake", decode_deferred_test).unwrap();
    control.borrow_mut().fail_next_draw = true;
    assert!(submit_deferred(&mut r, &canvas, &[rgba.clone()]).is_err());
    assert_eq!(r.device.resident_deferred_bytes.get(), CDRAM_GRANULE);
    assert!(rgba.native.resident_id().is_ok(), "game draw failure must not discard a successful upload");
    submit_deferred(&mut r, &canvas, &[rgba.clone(), compressed.clone()]).unwrap();
    assert_eq!(r.device.resident_deferred_bytes.get(), 2 * CDRAM_GRANULE);
    drop((rgba, compressed));
    assert_eq!(r.device.resident_deferred_bytes.get(), 0);
}

#[test]
fn frame_admission_reclaims_idle_cg_without_redecoding_or_submitting_partial_game_draws() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let active = r.create_target(2, 2, "active CG");
    let mut idle = Some(r.create_target(2, 2, "idle CG"));
    let idle_id = idle.as_ref().unwrap().tex.native.resident_id().unwrap().0;
    let reads = Rc::new(Cell::new(0));
    let load = { let reads = reads.clone(); Rc::new(move || {
        reads.set(reads.get() + 1);
        Ok(vec![2, 73])
    }) };
    let texture = r.defer_altered_reload([2, 2], [2, 2], 2, "UI miss", load, decode_deferred_test).unwrap();
    let mut encoder = r.encoder();
    r.try_draw(&mut encoder, &canvas, None, &[
        Quad::rect(active.tex.clone(), [0.0, 0.0, 2.0, 2.0], [1.0; 4]),
        Quad::rect(texture.clone(), [0.0, 0.0, 2.0, 2.0], [1.0; 4]),
    ]).unwrap();
    let available = r.device.call(|g| g.available_cdram()).unwrap();
    control.borrow_mut().external_cdram_bytes = available;
    control.borrow_mut().events.clear();
    let mut admissions = 0;
    r.try_present_with_admission(encoder, &canvas, |reserve| {
        admissions += 1;
        assert!(reserve().is_err(), "the existing idle CG blocks the single native allocation");
        assert!(control.borrow().events.is_empty(), "no partial frame or temporary upload before admission");
        drop(idle.take());
        reserve()
    }).unwrap();
    assert_eq!(admissions, 1);
    assert_eq!(reads.get(), 1, "native pressure retries must not reload or decode the same image");
    assert!(active.tex.native.resident_id().is_ok());
    let trace = control.borrow();
    assert_eq!(trace.events.iter().filter(|e| matches!(e, Event::Destroy(id) if *id == idle_id)).count(), 1);
    assert_eq!(trace.events.iter().filter(|e| matches!(e, Event::Draw { shader: EffectShader::Alter, .. })).count(), 0);
    assert_eq!(trace.events.iter().filter(|e| matches!(e, Event::Present(_))).count(), 1);
    assert!(matches!(trace.events.first(), Some(Event::Destroy(id)) if *id == idle_id));
}

#[test]
fn required_capture_recovers_from_actual_failure_despite_reported_free_memory() {
    for composite in [false, true] {
        let (r, control) = setup();
        let mut optional = Some(r.create_scene_target(CANVAS_W, CANVAS_H, "optional spare"));
        let idle_id = optional.as_ref().unwrap().tex.native.resident_id().unwrap().0;
        assert!(r.vita_cache_headroom().unwrap() > scene_bytes());
        control.borrow_mut().fail_texture_allocations = 2;
        control.borrow_mut().events.clear();
        let before = control.borrow().texture_allocation_attempts;
        let mut callbacks = 0;
        let reclaim = || { callbacks += 1; drop(optional.take()); scene_bytes() };
        let target = if composite {
            r.try_create_composite_target_reclaim(CANVAS_W, CANVAS_H, "screen capture", reclaim)
        } else { r.try_create_scene_target_reclaim(CANVAS_W, CANVAS_H, "old frame", reclaim) }.unwrap();
        assert_eq!(target.tex.physical_size(), [RENDER_W, RENDER_H]);
        assert_eq!(callbacks, 1);
        let trace = control.borrow();
        assert_eq!(trace.texture_allocation_attempts - before, 3);
        assert_eq!(trace.pressure_waits, 2);
        assert!(matches!(trace.events[0], Event::Destroy(id) if id == idle_id));
        assert!(matches!(trace.events[1], Event::Create { target: true, .. }));
    }
}

#[test]
fn required_scene_targets_can_reclaim_optional_memory_when_admission_itself_fails() {
    // Full captures and the half/quarter logical defocus pair have different
    // physical allocation charges but use the same pressure recovery.
    for (logical, label) in [([CANVAS_W, CANVAS_H], "old frame"),
        ([CANVAS_W / 2, CANVAS_H / 2], "filter defocus"),
        ([CANVAS_W / 4, CANVAS_H / 4], "backbuffer defocus")] {
        let (r, control) = setup();
        let mut optional = Some(r.create_scene_target(CANVAS_W, CANVAS_H, "optional spare"));
        let headroom = r.vita_cache_headroom().unwrap();
        control.borrow_mut().external_cdram_bytes = headroom;
        let before = control.borrow().texture_allocation_attempts;
        let mut callbacks = 0;
        let target = r.try_create_scene_target_reclaim(logical[0], logical[1], label, || {
            callbacks += 1; drop(optional.take()); scene_bytes()
        }).unwrap();
        assert_eq!(target.tex.physical_size(), scene_size(logical[0], logical[1]));
        assert_eq!(callbacks, 1);
        assert_eq!(control.borrow().texture_allocation_attempts - before, 1);
        assert_eq!(r.vita_cache_headroom().unwrap(), scene_bytes() - r.vita_target_allocation_bytes(&target).unwrap());
    }
}

#[test]
fn required_capture_persistent_failure_has_one_cache_cleanup_and_a_bounded_exit() {
    for releases_memory in [false, true] {
        let (mut r, control) = setup();
        let retained = r.create_scene_target(CANVAS_W, CANVAS_H, "complete canvas");
        let mut optional = Some(r.create_scene_target(CANVAS_W, CANVAS_H, "optional spare"));
        control.borrow_mut().events.clear();
        control.borrow_mut().fail_texture_allocations = usize::MAX;
        let before = control.borrow().texture_allocation_attempts;
        let mut callbacks = 0;
        let error = r.try_create_scene_target_reclaim(CANVAS_W, CANVAS_H, "old frame", || {
            callbacks += 1;
            if releases_memory { drop(optional.take()); scene_bytes() } else { 0 }
        }).err().unwrap();
        assert!(error.downcast_ref::<FramePreparationError>().is_some());
        assert_eq!(callbacks, 1);
        assert_eq!(control.borrow().texture_allocation_attempts - before, if releases_memory { 4 } else { 2 });
        assert!(!control.borrow().events.iter().any(|e|
            matches!(e, Event::Begin { .. } | Event::Copy { .. } | Event::Present(_))));
        r.try_present(r.encoder(), &retained).unwrap();
        assert!(matches!(control.borrow().events.last(), Some(Event::Present(_))));
    }
}

#[test]
fn required_capture_does_not_retry_or_clear_caches_for_non_memory_driver_errors() {
    let (r, control) = setup();
    let _retained = r.create_scene_target(CANVAS_W, CANVAS_H, "complete canvas");
    control.borrow_mut().render_target_limit = Some(r.device.gxm.borrow().live_render_targets());
    let before = control.borrow().texture_allocation_attempts;
    let error = r.try_create_scene_target_reclaim(CANVAS_W, CANVAS_H, "old frame", || {
        panic!("a non-memory driver error must not clear caches")
    }).err().unwrap();
    assert!(error.downcast_ref::<FramePreparationError>().is_some());
    assert!(error.downcast_ref::<TextureMemoryPressure>().is_none());
    assert_eq!(control.borrow().texture_allocation_attempts - before, 1);
    assert_eq!(control.borrow().pressure_waits, 0);
}

#[test]
fn required_capture_recovery_stops_when_optional_retirement_fails() {
    let (r, control) = setup();
    let mut optional = Some(r.create_scene_target(CANVAS_W, CANVAS_H, "optional spare"));
    control.borrow_mut().fail_texture_allocations = 2;
    let before = control.borrow().texture_allocation_attempts;
    let error = r.try_create_scene_target_reclaim(CANVAS_W, CANVAS_H, "old frame", || {
        control.borrow_mut().fail_next_retirement = true;
        drop(optional.take()); scene_bytes()
    }).err().unwrap();
    assert!(format!("{error:#}").contains("retirement failed"));
    assert!(error.downcast_ref::<FramePreparationError>().is_some());
    assert!(error.downcast_ref::<TextureMemoryPressure>().is_none());
    assert_eq!(control.borrow().texture_allocation_attempts - before, 2,
        "uncertain native retirement must not be followed by another allocation");
}

#[test]
fn repeated_ring_capture_and_release_returns_to_the_same_native_memory_baseline() {
    let mask = knife_perf::optimizations::mask();
    knife_perf::optimizations::set(mask | knife_perf::optimizations::TARGET_RING);
    let (mut r, control) = setup();
    let mut stage = r.create_scene_target(CANVAS_W, CANVAS_H, "stage");
    let canvas = r.create_composite_target(CANVAS_W, CANVAS_H, "canvas");
    let baseline = r.vita_cache_headroom().unwrap();
    let mut ring = producer_reuse::Ring::default();
    if knife_perf::memory_budget::GPU_TARGET_RING_BYTES == 0 {
        let identity = stage.tex.render_identity();
        let headroom = r.vita_cache_headroom().unwrap();
        for _ in 0..64 { ring.rotate(&r, &r.encoder(), &mut stage, &[], 1); }
        assert_eq!(ring.bytes(), 0);
        assert_eq!(stage.tex.render_identity(), identity);
        assert!(!ring.restore_if(&mut stage, Some(identity), &[], 1));
        assert!(ring.take_for_capture([CANVAS_W, CANVAS_H], [RENDER_W, RENDER_H], &[], 1).is_none());
        assert_eq!(r.vita_cache_headroom().unwrap(), headroom);
        knife_perf::optimizations::set(mask);
        return;
    }
    for _ in 0..64 {
        for _ in 0..8 { ring.rotate(&r, &r.encoder(), &mut stage, &[], 1); }
        assert_eq!(ring.bytes(), scene_bytes());
        let old = ring.take_for_capture([CANVAS_W, CANVAS_H], [RENDER_W, RENDER_H],
            &[stage.tex.render_identity().0, canvas.tex.render_identity().0], 1).unwrap();
        let attempts = control.borrow().texture_allocation_attempts;
        let mut enc = r.encoder(); r.copy_target(&mut enc, &stage, &old);
        r.try_present(enc, &canvas).unwrap();
        assert_eq!(control.borrow().texture_allocation_attempts, attempts);
        drop(old); r.vita_reclaim_idle().unwrap();
        assert_eq!(r.vita_cache_headroom().unwrap(), baseline, "no capture/ring owner may leak across cycles");
        assert_eq!(r.device.gxm.borrow().live_render_targets(), 2);
    }
    knife_perf::optimizations::set(mask);
}

#[test]
fn ring_capture_transfer_reuses_storage_and_excludes_incompatible_or_live_surfaces() {
    let mask = knife_perf::optimizations::mask();
    knife_perf::optimizations::set(mask | knife_perf::optimizations::TARGET_RING);
    let (mut r, control) = setup();
    let mut stage = r.create_scene_target(CANVAS_W, CANVAS_H, "stage");
    let canvas = r.create_composite_target(CANVAS_W, CANVAS_H, "canvas");
    let original_id = stage.tex.render_identity().0;
    let mut ring = producer_reuse::Ring::default();
    if knife_perf::memory_budget::GPU_TARGET_RING_BYTES == 0 {
        let identity = stage.tex.render_identity();
        let headroom = r.vita_cache_headroom().unwrap();
        for _ in 0..64 { ring.rotate(&r, &r.encoder(), &mut stage, &[], 1); }
        assert_eq!(ring.bytes(), 0);
        assert_eq!(stage.tex.render_identity(), identity);
        assert!(!ring.restore_if(&mut stage, Some(identity), &[], 1));
        assert!(ring.take_for_capture([CANVAS_W, CANVAS_H], [RENDER_W, RENDER_H], &[], 1).is_none());
        assert_eq!(r.vita_cache_headroom().unwrap(), headroom);
        knife_perf::optimizations::set(mask);
        return;
    }
    ring.rotate(&r, &r.encoder(), &mut stage, &[], 1);
    assert_eq!(ring.bytes(), scene_bytes());
    assert_ne!(stage.tex.render_identity().0, original_id);
    let attempts = control.borrow().texture_allocation_attempts;
    let logical = [CANVAS_W, CANVAS_H]; let physical = [RENDER_W, RENDER_H];
    assert!(ring.take_for_capture([1, 1], physical, &[], 1).is_none());
    assert!(ring.take_for_capture(logical, [1, 1], &[], 1).is_none());
    assert!(ring.take_for_capture(logical, physical, &[original_id], 1).is_none());
    assert_eq!(ring.bytes(), scene_bytes());
    let old = ring.take_for_capture(logical, physical,
        &[stage.tex.render_identity().0, canvas.tex.render_identity().0], 1).unwrap();
    assert_eq!(old.tex.render_identity().0, original_id);
    assert_eq!(ring.bytes(), 0);
    assert_eq!(ring.release(1), 0, "capture owns its storage; releasing the empty ring must not retire it");
    control.borrow_mut().events.clear();
    let mut enc = r.encoder(); r.copy_target(&mut enc, &stage, &old);
    r.try_present(enc, &canvas).unwrap();
    assert_eq!(control.borrow().texture_allocation_attempts, attempts);
    assert!(control.borrow().events.iter().any(|e| matches!(e, Event::Copy { src, dst } if src != dst)));
    assert!(!control.borrow().events.iter().any(|e| matches!(e, Event::Create { .. } | Event::Destroy(_))));
    knife_perf::optimizations::set(mask);
}

#[test]
fn target_ring_restores_exact_memoized_output_without_copying() {
    let mask = knife_perf::optimizations::mask();
    let _options = OptimizationScope::set(mask
        | knife_perf::optimizations::TARGET_RING
        | knife_perf::optimizations::PRODUCER_REUSE);
    let (mut r, _control) = setup();
    let mut stage = r.create_scene_target(CANVAS_W, CANVAS_H, "stage");
    let memoized = stage.tex.render_identity();
    let mut ring = producer_reuse::Ring::default();
    if knife_perf::memory_budget::GPU_TARGET_RING_BYTES == 0 {
        let identity = stage.tex.render_identity();
        let headroom = r.vita_cache_headroom().unwrap();
        for _ in 0..64 { ring.rotate(&r, &r.encoder(), &mut stage, &[], 1); }
        assert_eq!(ring.bytes(), 0);
        assert_eq!(stage.tex.render_identity(), identity);
        assert!(!ring.restore_if(&mut stage, Some(identity), &[], 1));
        assert!(ring.take_for_capture([CANVAS_W, CANVAS_H], [RENDER_W, RENDER_H], &[], 1).is_none());
        assert_eq!(r.vita_cache_headroom().unwrap(), headroom);
        knife_perf::optimizations::set(mask);
        return;
    }
    ring.rotate(&r, &r.encoder(), &mut stage, &[], 1);
    assert_ne!(stage.tex.render_identity(), memoized);
    assert!(ring.restore_if(&mut stage, Some(memoized), &[], 1));
    assert_eq!(stage.tex.render_identity(), memoized);
    assert!(!ring.restore_if(&mut stage,
        Some((memoized.0, memoized.1.wrapping_add(1))), &[], 1));
}

#[test]
fn required_target_allocation_failure_is_recoverable_before_recorded_commands_run() {
    let (mut r, control) = setup();
    let canvas = r.create_scene_target(CANVAS_W, CANVAS_H, "previous complete canvas");
    let mut pending = r.encoder();
    r.try_draw(&mut pending, &canvas, Some([1.; 4]), &[]).unwrap();
    let before = control.borrow().texture_allocation_attempts;
    control.borrow_mut().events.clear();
    control.borrow_mut().fail_texture_allocations = usize::MAX;
    let error = r.try_create_scene_target(CANVAS_W, CANVAS_H, "old frame").err().unwrap();
    assert!(error.downcast_ref::<FramePreparationError>().is_some(),
        "a required target failure must use the same retained-frame recovery as deferred uploads: {error:#}");
    assert_eq!(control.borrow().texture_allocation_attempts - before, 2);
    drop(pending);
    assert!(control.borrow().events.is_empty(), "recording must not modify the retained canvas");
    r.try_present(r.encoder(), &canvas).unwrap();
    assert_eq!(control.borrow().events.len(), 1);
    assert!(matches!(control.borrow().events[0], Event::Present(_)));
}

#[test]
fn frame_preparation_pressure_is_recoverable_before_any_frame_submission() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "previous complete canvas");
    let tex = r.defer_altered([2, 2], [2, 2], Arc::from([2, 117]), "missing", decode_deferred_test).unwrap();
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &canvas, None, &[Quad::rect(tex, [0., 0., 2., 2.], [1.; 4])]).unwrap();
    let available = r.vita_cache_headroom().unwrap();
    control.borrow_mut().external_cdram_bytes = available;
    control.borrow_mut().events.clear();
    let error = r.try_present(enc, &canvas).unwrap_err();
    assert!(error.downcast_ref::<FramePreparationError>().is_some());
    assert!(is_texture_memory_pressure(&error));
    assert!(format!("{error:#}").contains("physical-page admission failed"));
    assert!(control.borrow().events.is_empty(), "the previous complete stage remains untouched");
    let allocations = control.borrow().texture_allocation_attempts;
    let retained = r.encoder();
    r.try_present(retained, &canvas).unwrap();
    assert_eq!(control.borrow().texture_allocation_attempts, allocations);
    assert!(matches!(control.borrow().events.last(), Some(Event::Present(_))),
        "the previous canvas remains displayable without allocating another texture");
}

#[test]
fn stale_zero_free_memory_does_not_reject_a_valid_native_allocation() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "stale-headroom-canvas");
    let tex = r.defer_altered([2, 2], [2, 2], Arc::from([2, 117]),
        "stale-headroom-atlas", decode_deferred_test).unwrap();
    let before = control.borrow().texture_allocation_attempts;
    control.borrow_mut().reported_cdram_free = Some(0);
    submit_deferred(&mut r, &canvas, &[tex.clone()]).unwrap();
    assert!(tex.native.resident_id().is_ok());
    assert_eq!(control.borrow().texture_allocation_attempts - before, 1);
    assert!(matches!(control.borrow().events.last(), Some(Event::Present(_))));
}

#[test]
fn stale_zero_free_memory_does_not_reject_an_immediate_image_upload() {
    let (r, control) = setup();
    let before = control.borrow().texture_allocation_attempts;
    control.borrow_mut().reported_cdram_free = Some(0);
    let pixels = [255u8; 2 * 2 * 4];
    let image = r.try_upload(2, 2, Upload::Rgba8(&pixels), "immediate-image").unwrap();
    assert!(image.native.resident_id().is_ok());
    assert_eq!(control.borrow().texture_allocation_attempts - before, 1);
}

#[test]
fn stale_headroom_allows_dxt_upload_without_changing_the_payload_or_reloading() {
    for format in [0x8500_0000, 0x8700_0000] {
        let (mut r, control) = setup();
        let canvas = r.create_target(2, 2, "stale-dxt-canvas");
        let bytes = gxt_fixture([4, 4], format);
        let reads = Rc::new(Cell::new(0));
        let tex = defer_test_gxt(&r, &bytes, {
            let bytes = bytes.clone(); let reads = reads.clone();
            Rc::new(move || { reads.set(reads.get() + 1); Ok(bytes.clone()) })
        }).unwrap();
        control.borrow_mut().reported_cdram_free = Some(0);
        let before = control.borrow().texture_allocation_attempts;
        submit_deferred(&mut r, &canvas, &[tex.clone()]).unwrap();
        assert!(tex.native.resident_id().is_ok());
        assert_eq!(reads.get(), 1);
        assert_eq!(control.borrow().texture_allocation_attempts - before, 1);
        assert_eq!(control.borrow().events.iter()
            .filter(|e| matches!(e, Event::CreateCompressed { .. })).count(), 1);
    }
}

#[test]
fn stale_headroom_does_not_bypass_the_deferred_cache_budget() {
    let (r, control) = setup();
    r.device.deferred_budget.set(0);
    control.borrow_mut().reported_cdram_free = Some(0);
    let before = control.borrow().texture_allocation_attempts;
    let mut admit = |reserve: &mut dyn FnMut() -> Result<()>, _reason| reserve().map(|_| true);
    let error = admit_deferred_upload(&r.device, CDRAM_GRANULE, &HashSet::new(), &mut admit).unwrap_err();
    assert!(is_texture_memory_pressure(&error));
    assert!(format!("{error:#}").contains("deferred texture budget"));
    assert_eq!(control.borrow().texture_allocation_attempts, before);
}

#[test]
fn render_targets_use_real_reservations_even_when_free_memory_queries_are_stale() {
    let (r, control) = setup();
    control.borrow_mut().reported_cdram_free = Some(0);
    let before = control.borrow().texture_allocation_attempts;
    let target = r.try_create_target(2, 2, "physically-reserved-rt").unwrap();
    assert!(target.tex.native.resident_id().is_ok());
    assert_eq!(control.borrow().texture_allocation_attempts, before + 1);
    control.borrow_mut().external_cdram_bytes = r.device.call(|g| g.actual_cdram_available()).unwrap();
    assert!(r.try_create_target(2, 2, "exhausted-rt").is_err());
    assert_eq!(control.borrow().texture_allocation_attempts, before + 1);
}

#[test]
fn zero_headroom_with_real_exhaustion_stops_and_keeps_the_previous_frame() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "previous-canvas");
    let active = r.defer_altered([2, 2], [2, 2], Arc::from([2, 117]),
        "pinned-image", decode_deferred_test).unwrap();
    submit_deferred(&mut r, &canvas, &[active.clone()]).unwrap();
    let active_id = active.native.resident_id().unwrap().0;
    let missing = r.defer_altered([2, 2], [2, 2], Arc::from([2, 118]),
        "missing-image", decode_deferred_test).unwrap();
    let available = r.vita_cache_headroom().unwrap();
    control.borrow_mut().external_cdram_bytes = available;
    control.borrow_mut().reported_cdram_free = Some(0);
    control.borrow_mut().events.clear();
    let before = control.borrow().texture_allocation_attempts;
    // A real storage reservation detects exhaustion before any upload attempt.
    let error = submit_deferred(&mut r, &canvas, &[active.clone(), missing.clone()]).unwrap_err();
    assert!(error.downcast_ref::<FramePreparationError>().is_some());
    assert_eq!(control.borrow().texture_allocation_attempts - before, 0);
    assert_eq!(active.native.resident_id().unwrap().0, active_id);
    assert!(missing.native.resident_id().is_err());
    assert!(control.borrow().events.is_empty());
    r.try_present(r.encoder(), &canvas).unwrap();
    assert_eq!(control.borrow().texture_allocation_attempts - before, 0);
    assert!(matches!(control.borrow().events.last(), Some(Event::Present(_))));
}

#[test]
fn submitted_driver_failure_is_not_a_safe_frame_preparation_error() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "driver-failure-canvas");
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &canvas, None,
        &[Quad::rect(r.white.clone(), [0., 0., 2., 2.], [1.; 4])]).unwrap();
    control.borrow_mut().fail_next_draw = true;
    let error = r.try_present(enc, &canvas).unwrap_err();
    assert!(error.downcast_ref::<FramePreparationError>().is_none(),
        "an already submitted frame cannot be restored as if no GPU writes occurred");
    assert!(control.borrow().events.iter().any(|event| matches!(event, Event::Begin { .. })));
}

#[test]
fn frame_admission_keeps_complete_frame_pins_and_does_not_retry_native_upload_failure() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let bytes = gxt_fixture([4, 4], 0x8500_0000);
    let a = defer_test_gxt(&r, &bytes, { let b = bytes.clone(); Rc::new(move || Ok(b.clone())) }).unwrap();
    let b = defer_test_gxt(&r, &bytes, { let b = bytes.clone(); Rc::new(move || Ok(b.clone())) }).unwrap();
    submit_deferred(&mut r, &canvas, &[a.clone()]).unwrap();
    r.device.deferred_budget.set(CDRAM_GRANULE);
    let record = |r: &mut Renderer| {
        let mut enc = r.encoder();
        r.try_draw(&mut enc, &canvas, None, &[
            Quad::rect(a.clone(), [0.0, 0.0, 2.0, 2.0], [1.0; 4]),
            Quad::rect(b.clone(), [0.0, 0.0, 2.0, 2.0], [1.0; 4]),
        ]).unwrap();
        enc
    };
    let mut calls = 0;
    control.borrow_mut().events.clear();
    let enc = record(&mut r);
    assert!(r.try_present_with_admission(enc, &canvas, |reserve| { calls += 1; reserve() }).is_err());
    assert_eq!(calls, 0, "a frame larger than its budget fails before cross-cache eviction");
    assert!(a.native.resident_id().is_ok());
    assert!(control.borrow().events.is_empty());
    r.device.deferred_budget.set(2 * CDRAM_GRANULE);
    control.borrow_mut().fail_next_compressed_create = true;
    let enc = record(&mut r);
    assert!(r.try_present_with_admission(enc, &canvas, |reserve| { calls += 1; reserve() }).is_err());
    assert_eq!(calls, 1, "only admission retries; a native upload failure is propagated");
    assert!(a.native.resident_id().is_ok() && b.native.resident_id().is_err());
    assert!(!control.borrow().events.iter().any(|e| matches!(e, Event::Present(_) | Event::Draw { shader: EffectShader::Sprite, .. })));
}

#[test]
fn gxt_deferred_upload_is_lazy_immutable_and_skips_decode_and_alter() {
    for (format, payload) in [(0x8500_0000, 8), (0x8700_0000, 16)] {
        let (mut r, control) = setup();
        let canvas = r.create_target(2, 2, "canvas-test");
        let reads = Rc::new(Cell::new(0));
        let bytes = gxt_fixture([4, 4], format);
        let load = { let reads = reads.clone(); let bytes = bytes.clone();
            Rc::new(move || { reads.set(reads.get() + 1); Ok(bytes.clone()) }) };
        control.borrow_mut().events.clear();
        let tex = defer_test_gxt(&r, &bytes, load).unwrap();
        assert_eq!(tex.physical_size(), [4, 4]);
        assert_eq!(tex.uv_extent(), [8.0, 8.0]);
        assert_eq!(tex.uv_max(), [1.0, 1.0]);
        assert_eq!(tex.native.allocation_bytes().unwrap(), CDRAM_GRANULE);
        let mut discarded = r.encoder();
        r.try_draw(&mut discarded, &canvas, None, &[Quad::rect(tex.clone(), [0.0, 0.0, 2.0, 2.0], [1.0; 4])]).unwrap();
        drop(discarded);
        assert_eq!(reads.get(), 0);
        assert!(control.borrow().events.is_empty());
        for _ in 0..2 { submit_deferred(&mut r, &canvas, &[tex.clone()]).unwrap(); }
        assert_eq!(reads.get(), 1);
        assert_eq!(r.device.encoded_bytes.get(), 0);
        let trace = control.borrow();
        assert_eq!(trace.events.iter().filter(|e| matches!(e, Event::CreateCompressed {
            payload_bytes, srgb: false, linear: true, size: [4, 4], .. } if *payload_bytes == payload)).count(), 1);
        assert!(!trace.events.iter().any(|e| matches!(e, Event::Create { .. }
            | Event::Draw { shader: EffectShader::Alter, .. })));
        drop(trace);
        assert!(r.try_write_region(&tex, [0, 0, 1, 1], 4, &[0; 4]).is_err());
        let id = tex.native.resident_id().unwrap();
        assert!(r.device.call(|g| g.read_texture(&id)).is_err());
        assert!(r.device.call(|g| g.copy_texture(&id, &id)).is_err());
    }
}

#[test]
fn gxt_payload_charges_backing_blocks_and_cache_pins_then_reloads_after_eviction() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    // 513x257 rounds to 1024x512 DXT1: one 256 KiB allocation, versus
    // three for pitched RGBA. The file's zero alignment bytes are not charged.
    let bytes = gxt_fixture([513, 257], 0x8500_0000);
    let reads = Rc::new(Cell::new(0));
    let load = { let reads = reads.clone(); let bytes = bytes.clone();
        Rc::new(move || { reads.set(reads.get() + 1); Ok(bytes.clone()) }) };
    let a = defer_test_gxt(&r, &bytes, load).unwrap();
    let b = defer_test_gxt(&r, &bytes, { let b = bytes.clone(); Rc::new(move || Ok(b.clone())) }).unwrap();
    assert_eq!(a.native.allocation_bytes().unwrap(), CDRAM_GRANULE);
    r.device.deferred_budget.set(CDRAM_GRANULE);
    submit_deferred(&mut r, &canvas, &[a.clone()]).unwrap();
    control.borrow_mut().events.clear();
    assert!(submit_deferred(&mut r, &canvas, &[a.clone(), b.clone()]).is_err());
    assert!(a.native.resident_id().is_ok());
    assert!(control.borrow().events.is_empty());
    submit_deferred(&mut r, &canvas, &[b]).unwrap();
    assert!(a.native.resident_id().is_err());
    submit_deferred(&mut r, &canvas, &[a]).unwrap();
    assert_eq!(reads.get(), 2);
}

#[test]
fn compressed_and_rgba_preparation_share_headroom_without_an_unneeded_bake_peak() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let bytes = gxt_fixture([960, 540], 0x8500_0000); // 2 native blocks
    let compressed = defer_test_gxt(&r, &bytes, { let b = bytes.clone(); Rc::new(move || Ok(b.clone())) }).unwrap();
    let rgba = r.defer_altered([2, 2], [2, 2], Arc::from([2, 90]), "rgba", decode_deferred_test).unwrap();
    let available = r.device.call(|g| g.available_cdram()).unwrap();
    control.borrow_mut().external_cdram_bytes = available - 3 * CDRAM_GRANULE;
    control.borrow_mut().events.clear();
    // The2-block compressed payload and1-block RGBA payload fit exactly,
    // without an Alter temporary. Submission retains the original draw order.
    submit_deferred(&mut r, &canvas, &[compressed.clone(), rgba.clone()]).unwrap();
    assert_eq!(r.device.call(|g| g.available_cdram()).unwrap(), 0);
    let trace = control.borrow();
    let actual: Vec<_> = trace.events.iter().filter_map(|e| match e {
        Event::Draw { shader: EffectShader::Sprite, textures, .. } => textures[0], _ => None,
    }).collect();
    assert_eq!(actual, [compressed.native.resident_id().unwrap().0, rgba.native.resident_id().unwrap().0]);
}

#[test]
fn malformed_or_changed_gxt_fails_before_eviction_or_upload_and_failed_create_can_retry() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let idle = r.defer_altered([2, 2], [2, 2], Arc::from([2, 45]), "idle", decode_deferred_test).unwrap();
    submit_deferred(&mut r, &canvas, &[idle.clone()]).unwrap();
    r.device.deferred_budget.set(CDRAM_GRANULE);
    let bytes = gxt_fixture([4, 4], 0x8700_0000);
    let never: Rc<dyn Fn() -> Result<Vec<u8>>> = Rc::new(|| panic!("registration must not read"));
    let mut malformed = bytes.clone(); malformed[52..56].copy_from_slice(&0x8900_0000u32.to_le_bytes());
    assert!(defer_test_gxt(&r, &malformed, never.clone()).is_err());
    assert!(r.defer_gxt_altered_reload([8, 8], [3, 4], &bytes, "mismatch", never, extract_test_gxt).is_err());
    let mut changed_size = bytes.clone(); changed_size[56..58].copy_from_slice(&3u16.to_le_bytes());
    let mut changed_layout = bytes.clone(); changed_layout[48..52].copy_from_slice(&0u32.to_le_bytes());
    let mut changed_outer = bytes.clone(); changed_outer.push(0);
    let mut changed_format = bytes.clone(); changed_format[52..56].copy_from_slice(&0x8500_0000u32.to_le_bytes());
    changed_format[72..80].fill(0); // valid DXT1, same storage/file length
    let loaders: Vec<Rc<dyn Fn() -> Result<Vec<u8>>>> = [changed_size, changed_layout, changed_outer, changed_format]
        .into_iter().map(|data| Rc::new(move || Ok(data.clone())) as _).chain(
            [Rc::new(|| bail!("synthetic read failure")) as Rc<dyn Fn() -> Result<Vec<u8>>>]).collect();
    for load in loaders {
        let tex = defer_test_gxt(&r, &bytes, load).unwrap();
        control.borrow_mut().events.clear();
        assert!(submit_deferred(&mut r, &canvas, &[tex.clone()]).is_err());
        assert!(idle.native.resident_id().is_ok());
        assert!(tex.native.resident_id().is_err());
        assert!(control.borrow().events.is_empty());
    }
    let tex = defer_test_gxt(&r, &bytes, { let b = bytes.clone(); Rc::new(move || Ok(b.clone())) }).unwrap();
    control.borrow_mut().fail_next_compressed_create = true;
    assert!(submit_deferred(&mut r, &canvas, &[tex.clone()]).is_err());
    assert!(tex.native.resident_id().is_err());
    assert!(control.borrow().active.is_none());
    submit_deferred(&mut r, &canvas, &[tex.clone()]).unwrap();
    assert!(tex.native.resident_id().is_ok());
}

#[test]
fn deferred_menu_batch_fits_native_peak_without_changing_draw_order() {
    fn decode_rect(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>, bool)> {
        ensure!(bytes.len() == 5, "invalid encoded rectangle");
        let width = u32::from(u16::from_le_bytes([bytes[0], bytes[1]]));
        let height = u32::from(u16::from_le_bytes([bytes[2], bytes[3]]));
        Ok((width, height, vec![bytes[4]; (width * height * 4) as usize], true))
    }
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let make = |[w, h]: [u16; 2], value| {
        let [wl, wh] = w.to_le_bytes();
        let [hl, hh] = h.to_le_bytes();
        r.defer_altered([u32::from(w), u32::from(h)], [u32::from(w), u32::from(h)],
            Arc::from([wl, wh, hl, hh, value]), "menu-test", decode_rect).unwrap()
    };
    let pinned = make([2, 2], 10);
    let small_a = make([2, 2], 20);
    let small_b = make([3, 3], 30);
    let large = make([960, 440], 40);
    submit_deferred(&mut r, &canvas, &[pinned.clone()]).unwrap();
    let pinned_id = pinned.native.resident_id().unwrap().0;
    assert_eq!(large.native.allocation_bytes().unwrap(), 7 * CDRAM_GRANULE);
    let available = r.device.call(|g| g.available_cdram()).unwrap();
    {
        let mut trace = control.borrow_mut();
        // Exactly the three new native images fit:1+1+7blocks, no double peak.
        trace.external_cdram_bytes = available - 9 * CDRAM_GRANULE;
        trace.events.clear();
    }
    let frame = [small_a.clone(), small_b.clone(), large.clone(), pinned.clone()];
    submit_deferred(&mut r, &canvas, &frame).unwrap();
    assert_eq!(pinned.native.resident_id().unwrap().0, pinned_id);
    let expected: Vec<_> = frame.iter().map(|t| t.native.resident_id().unwrap().0).collect();
    let trace = control.borrow();
    let drawn: Vec<_> = trace.events.iter().filter_map(|event| match event {
        Event::Draw { shader: EffectShader::Sprite, textures, .. } => textures[0],
        _ => None,
    }).collect();
    assert_eq!(drawn, expected, "uploads may be scheduled independently of game draw order");
    assert!(!trace.events.iter().any(|event| matches!(event, Event::Destroy(id) if *id == pinned_id)));
}

#[test]
fn deferred_native_headroom_reserves_single_upload_and_protects_all_frame_textures() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let make = |n| r.defer_altered([2, 2], [2, 2], Arc::from([2, n]), "lazy", decode_deferred_test).unwrap();
    let a = make(11);
    let b = make(22);
    let c = make(33);
    submit_deferred(&mut r, &canvas, &[a.clone()]).unwrap();
    submit_deferred(&mut r, &canvas, &[b.clone()]).unwrap();
    let old_a = a.native.resident_id().unwrap().0;
    let old_b = b.native.resident_id().unwrap().0;
    let used = 48 * 1024 * 1024 - r.device.call(|g| g.available_cdram()).unwrap();
    // No block remains. A is older than B but the complete next frame
    // requires A, so B must retire before the single allocation for C.
    {
        let mut trace = control.borrow_mut();
        trace.cdram_limit = Some(used);
        trace.events.clear();
    }
    submit_deferred(&mut r, &canvas, &[a.clone(), c.clone()]).unwrap();
    assert_eq!(a.native.resident_id().unwrap().0, old_a);
    assert!(b.native.resident_id().is_err());
    assert!(c.native.resident_id().is_ok());
    let trace = control.borrow();
    let retired = trace.events.iter().position(|e| matches!(e, Event::Destroy(id) if *id == old_b)).unwrap();
    let allocation = trace.events.iter().position(|e| matches!(e, Event::Create { .. })).unwrap();
    assert!(retired < allocation, "native peak must be reserved before the native allocation");
}

#[test]
fn deferred_native_headroom_failure_has_no_partial_bake_or_game_submission() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let a = r.defer_altered([2, 2], [2, 2], Arc::from([2, 12]), "pinned", decode_deferred_test).unwrap();
    let b = r.defer_altered([2, 2], [2, 2], Arc::from([2, 24]), "new", decode_deferred_test).unwrap();
    submit_deferred(&mut r, &canvas, &[a.clone()]).unwrap();
    let available = r.device.call(|g| g.available_cdram()).unwrap();
    {
        let mut trace = control.borrow_mut();
        // Other native owners consume all remaining space. Renderer policy
        // itself still has room, and no deferred texture may be evicted.
        trace.external_cdram_bytes = available;
        trace.events.clear();
    }
    let error = submit_deferred(&mut r, &canvas, &[a.clone(), b.clone()]).unwrap_err();
    assert!(format!("{error:#}").contains("CDRAM"));
    assert!(a.native.resident_id().is_ok());
    assert!(b.native.resident_id().is_err());
    assert!(control.borrow().events.is_empty(), "insufficient native headroom must fail before GPU allocation or passes");
}

#[test]
fn ordinary_target_reclaims_idle_cache_using_rounded_native_allocation() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let a = r.defer_altered([2, 2], [2, 2], Arc::from([2, 12]), "idle", decode_deferred_test).unwrap();
    submit_deferred(&mut r, &canvas, &[a.clone()]).unwrap();
    let available = r.device.call(|g| g.available_cdram()).unwrap();
    control.borrow_mut().external_cdram_bytes = available;
    control.borrow_mut().events.clear();
    let target = r.try_create_target(9, 2, "new-ordinary-target").unwrap();
    assert_eq!(target.tex.physical_size(), [9, 2]);
    assert!(a.native.resident_id().is_err());
    assert_eq!(r.device.call(|g| g.available_cdram()).unwrap(), 0);
    let trace = control.borrow();
    assert!(matches!(trace.events[0], Event::Destroy(_)));
    assert!(matches!(trace.events[1], Event::Create { size: [9, 2], .. }));
}

#[test]
fn ordinary_rgba_and_r8_account_for_pitch_before_memblock_rounding() {
    // Both raw layouts fit one 256 KiB block, but the native 8-pixel pitch
    // crosses that boundary. Exactly one idle atlas must be reclaimed.
    for (size, bpp) in [([257, 255], 4), ([1025, 255], 1)] {
        assert!((size[0] * size[1] * bpp) < CDRAM_GRANULE as u32);
        assert_eq!(native_allocation_bytes(size, bpp).unwrap(), 2 * CDRAM_GRANULE);
        let (mut r, control) = setup();
        let canvas = r.create_target(2, 2, "canvas-test");
        let a = r.defer_altered([2, 2], [2, 2], Arc::from([2, 12]), "idle", decode_deferred_test).unwrap();
        submit_deferred(&mut r, &canvas, &[a.clone()]).unwrap();
        let available = r.device.call(|g| g.available_cdram()).unwrap();
        control.borrow_mut().external_cdram_bytes = available - CDRAM_GRANULE;
        control.borrow_mut().events.clear();
        assert!(r.try_create_writable(size[0], size[1], bpp == 1, "pitch boundary").is_ok());
        assert!(a.native.resident_id().is_err());
        assert!(matches!(control.borrow().events[0], Event::Destroy(_)));
    }
}

#[test]
fn story_baked_image_reclaims_real_allocation_pressure_despite_reported_free_bytes() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let idle = r.defer_altered([2, 2], [2, 2], Arc::from([2, 12]), "idle", decode_deferred_test).unwrap();
    submit_deferred(&mut r, &canvas, &[idle.clone()]).unwrap();
    control.borrow_mut().reservation_blocked_by = Some(idle.native.resident_id().unwrap().0);
    control.borrow_mut().events.clear();
    // Exact failing AOK_A_21_00_N01_03_03 physical layout from the device log.
    assert!(r.device.call(|g| g.available_cdram()).unwrap() > 16 * 1024 * 1024);
    let rgba = vec![128; 1020 * 1016 * 4];
    let _image = r.try_upload_baked(1020, 1016, &rgba, "AOK_A_21_00_N01_03_03").unwrap();
    assert!(idle.native.resident_id().is_err(), "actual allocation pressure must evict an idle texture");
    assert!(matches!(control.borrow().events[0], Event::Destroy(_)));
    assert_eq!(control.borrow().events.iter().filter(|e| matches!(e, Event::Create { .. })).count(), 1);
}

#[test]
fn physical_allocation_pressure_preserves_complete_frame_pins_and_stops() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let a = r.defer_altered([2, 2], [2, 2], Arc::from([2, 12]), "pinned", decode_deferred_test).unwrap();
    let b = r.defer_altered([2, 2], [2, 2], Arc::from([2, 13]), "needed", decode_deferred_test).unwrap();
    submit_deferred(&mut r, &canvas, &[a.clone()]).unwrap();
    control.borrow_mut().reservation_blocked_by = Some(a.native.resident_id().unwrap().0);
    control.borrow_mut().reservation_attempts = 0;
    control.borrow_mut().events.clear();
    let error = submit_deferred(&mut r, &canvas, &[a.clone(), b.clone()]).unwrap_err();
    assert!(Renderer::is_image_memory_pressure(&error));
    assert!(a.native.resident_id().is_ok());
    assert!(b.native.resident_id().is_err());
    assert!(control.borrow().events.is_empty());
    assert_eq!(control.borrow().reservation_attempts, 2, "one probe, one fenced reclaim; no unbounded retry");
}

#[test]
fn fatal_reservation_error_is_not_retryable_image_pressure() {
    let (r, control) = setup();
    control.borrow_mut().reservation_attempts = 0;
    control.borrow_mut().fail_next_reservation = true;
    let error = r.try_reserve_image_upload(1020, 1016, 4, false).unwrap_err();
    assert!(!Renderer::is_image_memory_pressure(&error));
    assert_eq!(control.borrow().reservation_attempts, 1);
    assert!(control.borrow().events.is_empty());
    let error = r.try_reserve_image_upload(2049, 1016, 4, false).unwrap_err();
    assert!(!Renderer::is_image_memory_pressure(&error));
}

#[test]
fn opaque_bake_saves_native_pages_without_changing_any_pixel_or_source_byte() {
    let (mut r, control) = setup();
    let pixels: Vec<_> = (0..1020*1016).flat_map(|i| [i as u8,(i>>8) as u8,(i>>16) as u8,255]).collect();
    let original = pixels.clone();
    let tex = r.try_upload_baked(1020,1016,&pixels,"opaque-background").unwrap();
    assert_eq!(tex.native.bpp,3);
    assert_eq!(tex.native.allocation_bytes().unwrap(),3*1024*1024);
    assert_eq!(r.device.call(|g|g.read_texture(&tex.native.resident_id().unwrap())).unwrap(),original);
    assert_eq!(pixels,original,"source owner must not be mutated or re-encoded");
    assert_eq!(control.borrow().events.iter().filter(|e| matches!(e,Event::Create{..})).count(),1);
    let reload=pixels.clone();
    let tex=r.adopt_image_reload_owned(tex,1,"RGB reload",false,Rc::new(||Ok(vec![1])),
        Rc::new(move |_|Ok((1020,1016,reload.clone().into(),false)))).unwrap();
    let id=tex.native.id.borrow_mut().take().unwrap();r.device.retire(&id);
    tex.native.release_resident_charge().unwrap();
    let canvas=r.create_target(2,2,"RGB consumer");
    submit_deferred(&mut r,&canvas,&[tex.clone()]).unwrap();
    assert_eq!(tex.native.bpp,3);
    assert_eq!(r.device.call(|g|g.read_texture(&tex.native.resident_id().unwrap())).unwrap(),original);
}

#[test]
fn lossless_bake_preserves_partial_alpha_and_mutable_targets() {
    let (r,_) = setup();
    for alpha in [0,1,127,254] {
        let tex=r.try_upload_baked(1,1,&[1,2,3,alpha],"alpha-edge").unwrap();
        assert_eq!(tex.native.bpp,4);
    }
    let target=r.try_create_target(9,2,"mutable-target").unwrap();
    assert_eq!(target.tex.native.bpp,4);
    let ordinary=r.try_upload(1,1,Upload::Rgba8(&[1,2,3,255]),"mutable-source").unwrap();
    assert_eq!(ordinary.native.bpp,4);
}

#[test]
fn all_shipped_image_shapes_upload_and_reload_with_pitch_and_logical_size_intact() {
    let Ok(path) = std::env::var("KNIFE_IMAGE_LAYOUTS") else { return; };
    let layouts = std::fs::read_to_string(path).unwrap();
    let mut checked = 0;
    for line in layouts.lines() {
        let fields = line.split('\t').map(|s| s.parse::<u32>().unwrap()).collect::<Vec<_>>();
        let [w, h, codec, _strips] = fields.as_slice() else { panic!("bad layout fixture"); };
        for pooled in [0, knife_perf::optimizations::TEXTURE_POOL] {
            let _scope = OptimizationScope::set(pooled);
            let (mut r, control) = setup();
            let canvas = r.create_target(2, 2, "whole-pack-shape");
            let rgba: Arc<[u8]> = vec![128; (*w * *h * 4) as usize].into();
            let tex = r.try_upload_baked(*w, *h, &rgba, "shipped-shape").unwrap();
            // Overscan/logical size is independent of the native pixel layout.
            let logical = [*w * 2 + 1, *h * 2 + 1];
            let tex = GpuTexture::with_logical_size(tex, logical);
            let pixels = rgba.clone(); let width = *w; let height = *h;
            let tex = r.adopt_image_reload_owned(tex, 16, "shipped-shape", false,
                Rc::new(|| Ok(vec![1;16])), Rc::new(move |_| Ok((width, height, crate::PixelOwner::new(pixels.clone()), false))))
                .unwrap();
            let id = tex.native.id.borrow_mut().take().unwrap();
            r.device.retire(&id);
            tex.native.release_resident_charge().unwrap();
            submit_deferred(&mut r, &canvas, &[tex.clone()]).unwrap();
            assert_eq!(tex.physical_size(), [*w,*h], "codec {codec}");
            assert_eq!([tex.width,tex.height], logical);
            assert!(tex.native.resident_id().is_ok());
            assert_eq!(control.borrow().events.iter().filter(|e| matches!(e,
                Event::Create {size, target:false, ..} if *size==[*w,*h])).count(), 2);
        }
        checked += 1;
    }
    assert!(checked > 100, "whole pack layout fixture must be populated");
    println!("PASS {checked} shipped selected layouts: initial RGBA/grade upload and reload, pool on/off; SDK double only");
}

#[test]
fn immediate_native_encoded_upload_fits_one_allocation_instead_of_a_double_bake_peak() {
    let (r, control) = setup();
    let available = r.device.call(|g| g.available_cdram()).unwrap();
    control.borrow_mut().external_cdram_bytes = available - 3 * 1024 * 1024;
    let pixels = vec![120; 900 * 540 * 4];
    let texture = r.try_upload_altered(900, 540, Upload::Rgba8(&pixels), true, "IMG2328").unwrap();
    assert!(!texture.native.srgb && !texture.native.render_target);
    assert_eq!(r.device.call(|g| g.available_cdram()).unwrap(), 1024 * 1024);
    let trace = control.borrow();
    assert_eq!(trace.events.len(), 1);
    assert!(matches!(trace.events[0], Event::Create { size: [900, 540], srgb: false, target: false, .. }));
}

#[test]
fn allocation_failure_retries_long_and_wide_graded_art_without_losing_pixels() {
    for [width, height] in [[503, 2048], [2048, 503], [1314, 788], [960, 540]] {
        let (r, control) = setup();
        let pixels = vec![117; (width * height * 4) as usize];
        control.borrow_mut().fail_texture_allocations = 1;
        let before = control.borrow().texture_allocation_attempts;
        let texture = r.try_upload_baked(width, height, &pixels, "graded-art").unwrap();
        assert_eq!(texture.physical_size(), [width, height]);
        let id = texture.native.resident_id().unwrap();
        assert_eq!(r.device.call(|g| g.read_texture(&id)).unwrap(), pixels);
        assert_eq!(control.borrow().texture_allocation_attempts - before, 2);
        assert_eq!(control.borrow().pressure_waits, 1);
        assert!(!control.borrow().events.iter().any(|e| matches!(e, Event::Destroy(_))));
    }
}

#[test]
fn allocation_failure_reclaims_idle_gxt_and_preserves_every_current_frame_texture() {
    for format in [0x8500_0000, 0x8700_0000] {
        let (mut r, control) = setup();
        let canvas = r.create_target(2, 2, "allocation-recovery-canvas");
        let bytes = gxt_fixture([4, 4], format);
        let make = || defer_test_gxt(&r, &bytes, {
            let bytes = bytes.clone(); Rc::new(move || Ok(bytes.clone()))
        }).unwrap();
        let idle = make();
        let active = make();
        let missing = make();
        submit_deferred(&mut r, &canvas, &[idle.clone(), active.clone()]).unwrap();
        let idle_id = idle.native.resident_id().unwrap().0;
        let active_id = active.native.resident_id().unwrap().0;
        control.borrow_mut().events.clear();
        control.borrow_mut().fail_texture_allocations = 2;
        let before = control.borrow().texture_allocation_attempts;
        submit_deferred(&mut r, &canvas, &[active.clone(), missing.clone()]).unwrap();
        assert!(idle.native.resident_id().is_err());
        assert_eq!(active.native.resident_id().unwrap().0, active_id);
        assert!(missing.native.resident_id().is_ok());
        let trace = control.borrow();
        assert_eq!(trace.texture_allocation_attempts - before, 3);
        assert_eq!(trace.events.iter().filter(|e| matches!(e, Event::Destroy(id) if *id == idle_id)).count(), 1);
        assert!(!trace.events.iter().any(|e| matches!(e, Event::Destroy(id) if *id == active_id)));
        assert_eq!(trace.events.iter().filter(|e| matches!(e, Event::CreateCompressed { .. })).count(), 1);
        assert_eq!(trace.events.iter().filter(|e| matches!(e, Event::Present(_))).count(), 1);
    }
}

#[test]
fn allocation_failure_stops_after_bounded_recovery_and_keeps_active_frame_intact() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "allocation-failure-canvas");
    let bytes = gxt_fixture([4, 4], 0x8700_0000);
    let make = || defer_test_gxt(&r, &bytes, {
        let bytes = bytes.clone(); Rc::new(move || Ok(bytes.clone()))
    }).unwrap();
    let active = make();
    let missing = make();
    submit_deferred(&mut r, &canvas, &[active.clone()]).unwrap();
    let active_id = active.native.resident_id().unwrap().0;
    control.borrow_mut().events.clear();
    control.borrow_mut().fail_texture_allocations = usize::MAX;
    let before = control.borrow().texture_allocation_attempts;
    let error = submit_deferred(&mut r, &canvas, &[active.clone(), missing.clone()]).unwrap_err();
    assert!(format!("{error:#}").contains("injected native CDRAM allocation failure"));
    assert_eq!(control.borrow().texture_allocation_attempts - before, 2);
    assert_eq!(active.native.resident_id().unwrap().0, active_id);
    assert!(missing.native.resident_id().is_err());
    assert!(control.borrow().events.is_empty(), "a failed preparation must not submit a partial frame");
}

#[test]
fn allocation_failure_cannot_churn_the_complete_idle_cache() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "allocation-limit-canvas");
    let idle = (0..12).map(|value| r.defer_altered([2, 2], [2, 2],
        Arc::from([2, value]), "idle", decode_deferred_test).unwrap()).collect::<Vec<_>>();
    submit_deferred(&mut r, &canvas, &idle).unwrap();
    control.borrow_mut().events.clear();
    control.borrow_mut().fail_texture_allocations = usize::MAX;
    let before = control.borrow().texture_allocation_attempts;
    let error = r.try_upload_baked(503, 2048, &vec![117; 503 * 2048 * 4], "persistent-failure").err().unwrap();
    assert!(format!("{error:#}").contains("10 bounded attempts"));
    assert_eq!(control.borrow().texture_allocation_attempts - before, 10);
    assert_eq!(idle.iter().filter(|tex| tex.native.resident_id().is_ok()).count(), 4);
    assert!(!control.borrow().events.iter().any(|e| matches!(e, Event::Create { .. } | Event::Present(_))));
}

#[test]
fn allocation_failure_retries_a_decoded_reload_without_reading_or_decoding_twice() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "reload-recovery-canvas");
    let reads = Rc::new(Cell::new(0));
    let load = { let reads = reads.clone(); Rc::new(move || {
        reads.set(reads.get() + 1); Ok(vec![2, 117])
    }) };
    let tex = r.defer_altered_reload([2, 2], [2, 2], 2, "decoded-reload", load, decode_deferred_test).unwrap();
    control.borrow_mut().fail_texture_allocations = 1;
    let before = control.borrow().texture_allocation_attempts;
    submit_deferred(&mut r, &canvas, &[tex.clone()]).unwrap();
    assert_eq!(reads.get(), 1);
    assert_eq!(control.borrow().texture_allocation_attempts - before, 2);
    let id = tex.native.resident_id().unwrap();
    assert_eq!(r.device.call(|g| g.read_texture(&id)).unwrap(), vec![117; 16]);
}

#[test]
fn physical_pressure_escalates_to_game_caches_for_rgba_and_dxt_without_redecode() {
    for compressed in [false, true] {
        let (mut r, control) = setup();
        let canvas = r.create_target(2, 2, "canvas");
        let active = r.create_target(2, 2, "live story");
        let active_id = active.tex.native.resident_id().unwrap().0;
        let mut idle = Some(r.create_target(2, 2, "optional game cache"));
        let reads = Rc::new(Cell::new(0));
        let texture = if compressed {
            let bytes = gxt_fixture([4, 4], 0x8700_0000);
            let load = { let reads = reads.clone(); let bytes = bytes.clone();
                Rc::new(move || { reads.set(reads.get()+1); Ok(bytes.clone()) }) };
            defer_test_gxt(&r, &bytes, load).unwrap()
        } else {
            let load = { let reads = reads.clone();
                Rc::new(move || { reads.set(reads.get()+1); Ok(vec![2, 73]) }) };
            r.defer_altered_reload([2, 2], [2, 2], 2, "menu atlas", load, decode_deferred_test).unwrap()
        };
        let mut enc = r.encoder();
        r.try_draw(&mut enc, &canvas, None, &[
            Quad::rect(active.tex.clone(), [0.,0.,2.,2.], [1.;4]),
            Quad::rect(texture.clone(), [0.,0.,2.,2.], [1.;4]),
        ]).unwrap();
        control.borrow_mut().events.clear();
        control.borrow_mut().fail_texture_allocations = usize::MAX;
        let mut recoveries = 0;
        r.try_present_with_recovery(enc, &canvas, |operation, reason| {
            if reason == FrameAdmissionReason::AllocationRetry {
                recoveries += 1;
                assert!(!control.borrow().events.iter().any(|e| matches!(e, Event::Present(_) | Event::Draw { .. })));
                drop(idle.take());
                control.borrow_mut().fail_texture_allocations = 0;
            }
            operation().map(|_| true)
        }).unwrap();
        assert_eq!(recoveries, 1);
        assert_eq!(reads.get(), 1);
        assert_eq!(active.tex.native.resident_id().unwrap().0, active_id);
        assert!(texture.native.resident_id().is_ok());
        assert_eq!(control.borrow().events.iter().filter(|e| matches!(e, Event::Present(_))).count(), 1);
    }
}

#[test]
fn outer_allocation_recovery_is_once_per_frame_and_never_for_other_errors() {
    let (r, _) = setup();
    let calls = Cell::new(0);
    let mut used = false;
    let mut admit = |operation: &mut dyn FnMut() -> Result<()>, reason| {
        assert_eq!(reason, FrameAdmissionReason::AllocationRetry);
        calls.set(calls.get()+1);
        operation().map(|_| true)
    };
    let bad = retry_frame_allocation::<()>(&r.device, &mut admit, &mut used, || Err(anyhow!("corrupt source")));
    assert!(bad.is_err());
    assert!(!used);
    assert_eq!(calls.get(), 0);
    for _ in 0..2 {
        assert!(retry_frame_allocation::<()>(&r.device, &mut admit, &mut used,
            || Err(anyhow!("allocation denied").context(TextureMemoryPressure))).is_err());
    }
    assert_eq!(calls.get(), 1);
}

#[test]
fn all_image_classes_share_native_budget_and_release_back_to_baseline() {
    let (mut r, control) = setup();
    let baseline = r.vita_cache_headroom().unwrap();
    for kind in 0..5 {
        let texture = match kind {
            0 => r.try_upload(2, 2, Upload::R8(&[255;4]), "font").unwrap(),
            1 => r.try_upload_baked(2, 2, &[73;16], "graded CG").unwrap(),
            2 => r.try_create_scene_target(2, 2, "offscreen").unwrap().tex,
            3 => r.try_upload(2, 2, Upload::Rgba8(&[73;16]), "UI").unwrap(),
            _ => {
                let bytes = gxt_fixture([4,4], 0x8500_0000);
                let tex = defer_test_gxt(&r, &bytes, { let bytes=bytes.clone(); Rc::new(move || Ok(bytes.clone())) }).unwrap();
                let canvas = r.create_target(2, 2, "probe canvas");
                submit_deferred(&mut r, &canvas, &[tex.clone()]).unwrap();
                tex
            }
        };
        assert!(r.vita_cache_headroom().unwrap() < baseline, "class {kind} must be charged");
        drop(texture);
        // Retire submitted owners before checking the complete physical balance.
        r.device.call(|g| g.reclaim_retired(true)).unwrap();
        r.vita_reclaim_idle().unwrap();
        assert_eq!(r.vita_cache_headroom().unwrap(), baseline, "class {kind} leaked its allocation");
    }
    assert!(control.borrow().texture_allocation_attempts >= 5);
}

#[test]
fn immediate_r8_upload_uses_one_block_and_does_not_evict_an_idle_image() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let idle = r.defer_altered([2, 2], [2, 2], Arc::from([2, 12]), "idle", decode_deferred_test).unwrap();
    submit_deferred(&mut r, &canvas, &[idle.clone()]).unwrap();
    let available = r.device.call(|g| g.available_cdram()).unwrap();
    control.borrow_mut().external_cdram_bytes = available - 2 * CDRAM_GRANULE;
    control.borrow_mut().events.clear();
    // R8 needs one pitched block; no RGBA target or Alter pass exists.
    let pixels = vec![128; 257 * 255];
    let texture = r.try_upload_altered(257, 255, Upload::R8(&pixels), true, "R8-peak").unwrap();
    assert_eq!(texture.physical_size(), [257, 255]);
    assert!(idle.native.resident_id().is_ok());
    let trace = control.borrow();
    assert_eq!(trace.events.len(), 1);
    assert!(matches!(trace.events[0], Event::Create { format: TextureFormat::R8, srgb: false, target: false, .. }));
}

#[test]
fn invalid_immediate_alter_does_not_reclaim_idle_atlases() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let idle = r.defer_altered([2, 2], [2, 2], Arc::from([2, 12]), "idle", decode_deferred_test).unwrap();
    submit_deferred(&mut r, &canvas, &[idle.clone()]).unwrap();
    control.borrow_mut().external_cdram_bytes = r.device.call(|g| g.available_cdram()).unwrap();
    control.borrow_mut().events.clear();
    assert!(r.try_upload_altered(2, 2, Upload::Rgba8(&[1]), true, "short").is_err());
    assert!(r.try_upload_altered(2, 2, Upload::Bc1(&[1; 8]), true, "not-native-gxt").is_err());
    assert!(idle.native.resident_id().is_ok());
    assert!(control.borrow().events.is_empty());
}

#[test]
fn invalid_ordinary_allocation_does_not_evict_idle_cache() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let a = r.defer_altered([2, 2], [2, 2], Arc::from([2, 12]), "idle", decode_deferred_test).unwrap();
    submit_deferred(&mut r, &canvas, &[a.clone()]).unwrap();
    control.borrow_mut().external_cdram_bytes = r.device.call(|g| g.available_cdram()).unwrap();
    control.borrow_mut().events.clear();
    assert!(r.try_create_target(2049, 2, "invalid dimensions").is_err());
    assert!(a.native.resident_id().is_ok());
    assert!(control.borrow().events.is_empty());
}

#[test]
fn failed_pressure_retirement_poison_prevents_new_allocations() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let a = r.defer_altered([2, 2], [2, 2], Arc::from([2, 12]), "idle", decode_deferred_test).unwrap();
    submit_deferred(&mut r, &canvas, &[a.clone()]).unwrap();
    let available = r.device.call(|g| g.available_cdram()).unwrap();
    {
        let mut trace = control.borrow_mut();
        trace.external_cdram_bytes = available;
        trace.fail_next_retirement = true;
        trace.events.clear();
    }
    let error = r.try_create_target(2, 2, "retirement-error").err().expect("retirement must fail");
    assert!(format!("{error:#}").contains("retirement"));
    assert!(r.device.retirement_error.borrow().is_some(), "failed fence/retirement must poison the owner");
    assert!(r.try_create_target(2, 2, "poisoned-owner").is_err());
    assert!(control.borrow().events.is_empty());
}

#[test]
fn scene_owned_cg_can_release_residency_without_releasing_its_logical_handle() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    r.device.deferred_budget.set(2 * CDRAM_GRANULE);
    let reads = Rc::new(Cell::new(0));
    let make = |value| {
        let first = r.try_upload_altered(2, 2, Upload::Rgba8(&[value; 16]), true, "CG").unwrap();
        let load = { let reads = reads.clone(); Rc::new(move || {
            reads.set(reads.get() + 1); Ok(vec![2, value])
        }) };
        r.adopt_image_reload(first, 2, "CG", true, load, Rc::new(decode_deferred_test)).unwrap()
    };
    let hidden = make(12);
    let visible = make(24);
    let hidden_layer = hidden.clone();
    let original = hidden.native.resident_id().unwrap().0;
    assert_eq!(reads.get(), 0, "adopting a worker-decoded image must not decode it twice");
    submit_deferred(&mut r, &canvas, &[visible.clone()]).unwrap();
    let overlay = r.defer_altered([2, 2], [2, 2], Arc::from([2, 36]), "overlay", decode_deferred_test).unwrap();
    submit_deferred(&mut r, &canvas, &[visible.clone(), overlay.clone()]).unwrap();
    assert!(hidden.native.id.borrow().is_none(), "hidden stage ownership must not pin CDRAM");
    assert!(Arc::ptr_eq(&hidden, &hidden_layer));
    assert!(control.borrow().events.iter().any(|e| matches!(e, Event::Destroy(id) if *id == original)));
    submit_deferred(&mut r, &canvas, &[hidden_layer.clone(), visible.clone()]).unwrap();
    assert_eq!(reads.get(), 1);
    let scans = r.device.admission_scans.get();
    control.borrow_mut().events.clear();
    for _ in 0..120 {
        submit_deferred(&mut r, &canvas, &[hidden_layer.clone(), visible.clone()]).unwrap();
    }
    assert_eq!(reads.get(), 1, "resident scene must not repeatedly read/decode CGs");
    assert_eq!(r.device.admission_scans.get(), scans, "no per-frame LRU victim scans");
    assert!(!control.borrow().events.iter().any(|e| matches!(e, Event::Create { .. } | Event::Destroy(_))));
    drop((hidden, hidden_layer, visible, overlay));
    assert_eq!(r.device.resident_deferred_bytes.get(), 0);
}

#[test]
fn adopted_raw_and_cpu_baked_cg_reload_without_an_alter_pass() {
    for srgb in [false, true] {
        let (mut r, control) = setup();
        let canvas = r.create_target(2, 2, "canvas-test");
        r.device.deferred_budget.set(CDRAM_GRANULE);
        let pixels = [41u8; 16];
        let first = if srgb { r.try_upload_baked(2, 2, &pixels, "baked").unwrap() }
            else { r.try_upload(2, 2, Upload::Rgba8(&pixels), "raw").unwrap() };
        let decode = Rc::new(move |_: &[u8]| Ok((2, 2, pixels.to_vec(), srgb)));
        let image = r.adopt_image_reload(first, 1, "graded-or-raw", false,
            Rc::new(|| Ok(vec![1])), decode).unwrap();
        let other = r.defer_altered([2, 2], [2, 2], Arc::from([2, 12]), "other", decode_deferred_test).unwrap();
        submit_deferred(&mut r, &canvas, &[other]).unwrap();
        assert!(image.native.id.borrow().is_none());
        control.borrow_mut().events.clear();
        submit_deferred(&mut r, &canvas, &[image.clone()]).unwrap();
        assert!(control.borrow().events.iter().any(|e| matches!(e,
            Event::Create { srgb: actual, target: false, .. } if !*actual)));
        assert!(!control.borrow().events.iter().any(|e| matches!(e,
            Event::Draw { shader: EffectShader::Alter, .. })));
        assert_eq!(r.device.call(|g| g.read_texture(&image.native.resident_id().unwrap())).unwrap(), pixels);
    }
}

#[test]
fn deferred_reload_is_lazy_and_rereads_only_after_eviction() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    r.device.deferred_budget.set(CDRAM_GRANULE);
    let reads = Rc::new(Cell::new(0));
    let load = {
        let reads = reads.clone();
        Rc::new(move || { reads.set(reads.get() + 1); Ok(vec![2, 77]) })
    };
    let reload = r.defer_altered_reload([2, 2], [2, 2], 2, "reload", load, decode_deferred_test).unwrap();
    let other = r.defer_altered([2, 2], [2, 2], Arc::from([2, 24]), "other", decode_deferred_test).unwrap();
    assert_eq!(reads.get(), 0);
    assert_eq!(r.device.encoded_bytes.get(), 2, "only retained encoded bytes count permanently");
    control.borrow_mut().events.clear();
    let mut discarded = r.encoder();
    r.try_draw(&mut discarded, &canvas, None, &[Quad::rect(reload.clone(), [0.0, 0.0, 2.0, 2.0], [1.0; 4])]).unwrap();
    drop(discarded);
    assert_eq!(reads.get(), 0);
    assert!(control.borrow().events.is_empty());
    submit_deferred(&mut r, &canvas, &[reload.clone()]).unwrap();
    submit_deferred(&mut r, &canvas, &[reload.clone()]).unwrap();
    assert_eq!(reads.get(), 1);
    submit_deferred(&mut r, &canvas, &[other]).unwrap();
    assert!(reload.native.resident_id().is_err());
    submit_deferred(&mut r, &canvas, &[reload.clone()]).unwrap();
    assert_eq!(reads.get(), 2);
    assert_eq!(r.device.encoded_bytes.get(), 0);
    drop(reload);
    assert_eq!(r.device.encoded_bytes.get(), 0);
}

#[test]
fn deferred_reload_length_loader_and_decode_errors_do_not_reach_gpu() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let loaders: [Rc<dyn Fn() -> Result<Vec<u8>>>; 4] = [
        Rc::new(|| Ok(vec![2])),
        Rc::new(|| Ok(vec![2, 12, 99])),
        Rc::new(|| bail!("synthetic archive short read")),
        Rc::new(|| Ok(vec![0, 12])),
    ];
    for loader in loaders {
        let texture = r.defer_altered_reload([2, 2], [2, 2], 2, "bad reload", loader, decode_deferred_test).unwrap();
        control.borrow_mut().events.clear();
        assert!(submit_deferred(&mut r, &canvas, &[texture.clone()]).is_err());
        assert!(texture.native.resident_id().is_err());
        assert!(control.borrow().events.is_empty());
        assert_eq!(r.device.encoded_bytes.get(), 0);
    }
    let never: Rc<dyn Fn() -> Result<Vec<u8>>> = Rc::new(|| panic!("invalid descriptor must not load"));
    assert!(r.defer_altered_reload([2, 2], [2, 2], 0, "empty", never.clone(), decode_deferred_test).is_err());
    assert!(r.defer_altered_reload([2, 2], [2, 2], DEFERRED_SOURCE_BYTES + 1, "large", never, decode_deferred_test).is_err());
}

#[test]
fn deferred_images_allocate_only_when_submitted_and_remain_reusable() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    control.borrow_mut().events.clear();
    let texture = r.defer_altered([4, 4], [2, 2], Arc::from([2, 73]), "lazy", decode_deferred_test).unwrap();
    assert_eq!(texture.physical_size(), [2, 2]);
    assert_eq!(texture.uv_extent(), [4.0, 4.0]);
    assert!(control.borrow().events.is_empty());
    let quad = Quad::rect(texture.clone(), [0.0, 0.0, 2.0, 2.0], [1.0; 4]);
    let mut discarded = r.encoder();
    r.try_draw(&mut discarded, &canvas, None, &[quad.clone()]).unwrap();
    drop(discarded);
    assert!(control.borrow().events.is_empty());
    for _ in 0..2 {
        let mut encoder = r.encoder();
        r.try_draw(&mut encoder, &canvas, None, &[quad.clone()]).unwrap();
        r.try_present(encoder, &canvas).unwrap();
    }
    let events = &control.borrow().events;
    assert_eq!(events.iter().filter(|e| matches!(e, Event::Create { .. })).count(), 1);
    assert_eq!(events.iter().filter(|e| matches!(e, Event::Draw { shader: EffectShader::Alter, .. })).count(), 0);
}

#[test]
fn deferred_cache_evicts_inactive_resources_but_pins_the_whole_frame() {
    let (mut r, control) = setup();
    // Each tiny native allocation occupies a real 256 KiB CDRAM block.
    r.device.deferred_budget.set(2 * 256 * 1024);
    let canvas = r.create_target(2, 2, "canvas-test");
    let make = |n| r.defer_altered([2, 2], [2, 2], Arc::from([2, n]), "lazy", decode_deferred_test).unwrap();
    let a = make(11);
    let b = make(22);
    let c = make(33);
    let draw = |r: &mut Renderer, textures: &[TexRef]| {
        let quads = textures.iter().map(|t| Quad::rect(t.clone(), [0.0, 0.0, 2.0, 2.0], [1.0; 4])).collect::<Vec<_>>();
        let mut encoder = r.encoder();
        r.try_draw(&mut encoder, &canvas, None, &quads).unwrap();
        r.try_present(encoder, &canvas)
    };
    draw(&mut r, &[a.clone(), b.clone()]).unwrap();
    let first_a = a.native.resident_id().unwrap().0;
    draw(&mut r, &[b.clone(), c.clone()]).unwrap();
    assert!(a.native.resident_id().is_err());
    assert!(b.native.resident_id().is_ok());
    assert!(c.native.resident_id().is_ok());
    assert!(control.borrow().events.iter().any(|e| matches!(e, Event::Destroy(id) if *id == first_a)));
    draw(&mut r, &[a.clone()]).unwrap();
    assert_ne!(a.native.resident_id().unwrap().0, first_a);
    control.borrow_mut().events.clear();
    assert!(format!("{:#}", draw(&mut r, &[a.clone(), b.clone(), c.clone()]).unwrap_err()).contains("deferred texture budget"));
    assert!(control.borrow().events.is_empty(), "over-budget frame must fail before any GPU commands");
}

#[test]
fn deferred_decode_failure_precedes_submission_and_game_draw_failure_retains_upload() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "canvas-test");
    let texture = r.defer_altered([2, 2], [2, 2], Arc::from([2, 12]), "lazy", decode_deferred_test).unwrap();
    let quad = Quad::rect(texture.clone(), [0.0, 0.0, 2.0, 2.0], [1.0; 4]);
    let mut encoder = r.encoder();
    r.try_draw(&mut encoder, &canvas, None, &[quad.clone()]).unwrap();
    control.borrow_mut().fail_next_draw = true;
    assert!(r.try_present(encoder, &canvas).is_err());
    assert!(texture.native.resident_id().is_ok());
    assert_eq!(r.device.resident_deferred_bytes.get(), CDRAM_GRANULE);
    assert!(control.borrow().active.is_none());
    control.borrow_mut().events.clear();
    let mut encoder = r.encoder();
    r.try_draw(&mut encoder, &canvas, None, &[quad]).unwrap();
    r.try_present(encoder, &canvas).unwrap();
    assert!(texture.native.resident_id().is_ok());
    let invalid = r.defer_altered([2, 2], [2, 2], Arc::from([0, 12]), "bad-image", decode_deferred_test).unwrap();
    let mut encoder = r.encoder();
    r.try_draw(&mut encoder, &canvas, None, &[Quad::rect(invalid, [0.0, 0.0, 2.0, 2.0], [1.0; 4])]).unwrap();
    control.borrow_mut().events.clear();
    assert!(r.try_present(encoder, &canvas).is_err());
    assert!(control.borrow().events.is_empty());
}

#[test]
fn deferred_source_budget_ownership_and_immutability_are_enforced() {
    let (r, control) = setup();
    let texture = r.defer_altered([2, 2], [2, 2], Arc::from([2, 12]), "lazy", decode_deferred_test).unwrap();
    assert!(r.owns_texture(&texture));
    let (other, _) = setup();
    assert!(!other.owns_texture(&texture));
    assert!(other.try_write_region(&texture, [0, 0, 1, 1], 4, &[0; 4]).is_err());
    assert!(r.try_write_region(&texture, [0, 0, 1, 1], 4, &[0; 4]).is_err());
    assert_eq!(r.device.encoded_bytes.get(), 2);
    r.device.encoded_bytes.set(DEFERRED_SOURCE_BYTES);
    assert!(r.defer_altered([2, 2], [2, 2], Arc::from([2, 12]), "over-budget", decode_deferred_test).is_err());
    r.device.encoded_bytes.set(2);
    drop(texture);
    assert_eq!(r.device.encoded_bytes.get(), 0);
    assert!(control.borrow().events.is_empty());
}

fn commands(control: &Control) -> Vec<&'static str> {
    control
        .borrow()
        .events
        .iter()
        .filter_map(|event| {
            Some(match event {
                Event::Begin { .. } => "begin",
                Event::End => "end",
                Event::Draw {
                    shader: EffectShader::Ps,
                    ..
                } => "ps",
                Event::Draw { .. } => "draw",
                Event::Copy { .. } => "copy",
                Event::Present(_) => "present",
                _ => return None,
            })
        })
        .collect()
}

#[test]
fn recording_is_deferred_and_each_quad_keeps_flat_uniforms() {
    let (mut r, control) = setup();
    let target = r.create_scene_target(CANVAS_W, CANVAS_H, "test");
    let mut a = Quad::rect(r.white.clone(), [0.0, 0.0, 50.0, 50.0], [1.0; 4]);
    a.haze = [[0.1, 2.0, 0.25, 1.0], [0.2, 3.0, 0.5, 0.0]];
    let mut b = a.clone();
    b.haze[0][0] = 0.9;
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &target, Some([0.0; 4]), &[a.clone(), b.clone()])
        .unwrap();
    assert!(commands(&control).is_empty());
    r.try_present(enc, &target).unwrap();
    // A haze change is a shader uniform change, so these two quads must stay separate.
    assert_eq!(
        commands(&control),
        ["begin", "draw", "draw", "end", "present"]
    );
    let log = control.borrow();
    let draws: Vec<_> = log
        .events
        .iter()
        .filter_map(|e| {
            if let Event::Draw { vertices, .. } = e {
                Some(vertices)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(draws.len(), 2);
    assert!(draws[0].iter().all(|v| v.haze == a.haze));
    assert!(draws[1].iter().all(|v| v.haze == b.haze));
}

#[test]
fn ps_snapshots_are_between_passes_and_follow_each_preceding_draw() {
    let (mut r, control) = setup();
    let target = r.create_scene_target(CANVAS_W, CANVAS_H, "test");
    let ordinary = Quad::rect(r.white.clone(), [0.0, 0.0, 10.0, 10.0], [1.0; 4]);
    let mut ps = ordinary.clone();
    ps.blend = Blend::Ps(PsOp::Overlay);
    ps.shade = Shade::NoAlpha;
    let mut mask = RuleMask::new(r.white.clone(), 0.375);
    mask.flip = 3;
    mask.invert = true;
    mask.soft = 128.0;
    ps.rule = Some(mask);
    let mut enc = r.encoder();
    r.try_draw(
        &mut enc,
        &target,
        Some([0.0; 4]),
        &[ordinary.clone(), ps.clone(), ps, ordinary],
    )
    .unwrap();
    r.try_present(enc, &target).unwrap();
    assert_eq!(
        commands(&control),
        [
            // One pass spans consecutive draws into the same target, so the trailing
            // ordinary quad joins the pass the second PS draw reopened.
            "begin", "draw", "end", "copy", "begin", "ps", "end", "copy", "begin", "ps", "draw",
            "end", "present"
        ]
    );
    let log = control.borrow();
    let copies: Vec<_> = log
        .events
        .iter()
        .filter_map(|e| {
            if let Event::Copy { src, dst } = e {
                Some((*src, *dst))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(copies.len(), 2);
    assert_eq!(copies[0], copies[1]);
    for e in &log.events {
        if let Event::Draw {
            shader: EffectShader::Ps,
            blend,
            params,
            textures,
            ..
        } = e
        {
            assert_eq!(*blend, EffectBlend::Opaque);
            assert_eq!(
                *params,
                [
                    PsOp::Overlay as u32 as f32,
                    0.0,
                    RENDER_W as f32,
                    RENDER_H as f32,
                    0.375,
                    1031.0,
                    1.0,
                    0.0
                ]
            );
            assert_eq!(textures[1], Some(copies[0].1));
        }
    }
}

#[test]
fn all_ps_operations_preserve_their_numeric_contract() {
    let ops = [
        PsOp::Add,
        PsOp::Darken,
        PsOp::Lighten,
        PsOp::LinearBurn,
        PsOp::Burn,
        PsOp::Dodge,
        PsOp::DodgeAlpha,
        PsOp::Difference,
        PsOp::DifferenceAlpha,
        PsOp::Exclusion,
        PsOp::HardLight,
        PsOp::HardLightEx,
        PsOp::Overlay,
        PsOp::SoftLight,
        PsOp::Sub,
        PsOp::AddNoAlpha,
        PsOp::SubNoAlpha,
        PsOp::NoAlpha,
        PsOp::Normal,
        PsOp::DarkenColorAlpha,
        PsOp::LightenColorAlpha,
        PsOp::ScreenColorAlpha,
        PsOp::MultiplyDst,
        PsOp::Copy,
    ];
    let (mut r, control) = setup();
    let target = r.create_target(2, 2, "test");
    let quads: Vec<_> = ops
        .into_iter()
        .map(|op| {
            let mut q = Quad::rect(r.white.clone(), [0.0, 0.0, 2.0, 2.0], [1.0; 4]);
            q.blend = Blend::Ps(op);
            q
        })
        .collect();
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &target, None, &quads).unwrap();
    r.try_present(enc, &target).unwrap();
    let log = control.borrow();
    let values: Vec<_> = log
        .events
        .iter()
        .filter_map(|e| {
            if let Event::Draw {
                shader: EffectShader::Ps,
                params,
                ..
            } = e
            {
                Some(params[0] as u32)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(values, (1..=24).collect::<Vec<_>>());
}

#[test]
fn clipping_preserves_uvs_for_either_polygon_winding() {
    let (r, _) = setup();
    let mut q = Quad::rect(r.white.clone(), [0.0, 0.0, 100.0, 100.0], [1.0; 4]);
    let clip = [[25.0, 0.0], [75.0, 0.0], [75.0, 100.0], [25.0, 100.0]];
    for polygon in [clip, [clip[3], clip[2], clip[1], clip[0]]] {
        q.clip = Some(polygon);
        let vertices = quad_vertices(&q, [100.0, 100.0], [1.0; 2]).unwrap();
        assert_eq!(vertices.len(), 6);
        assert!(vertices.iter().all(|v| (-0.5..=0.5).contains(&v.pos[0])));
        for v in vertices {
            assert!((v.uv[0] - (v.pos[0] + 1.0) * 0.5).abs() < 1e-6);
        }
    }
}

#[test]
fn logical_density_soft_clip_and_texture_coordinates_are_independent() {
    let (r, _) = setup();
    let image = r.upload(65, 33, Upload::Rgba8(&vec![0; 65 * 33 * 4]), "image");
    let image = GpuTexture::with_logical_size(image, [130, 66]);
    assert_eq!(image.physical_size(), [65, 33]);
    assert_eq!(image.uv_max(), [1.0; 2]);
    assert_eq!(image.uv_extent(), [130.0, 66.0]);
    assert_eq!(scene_size(481, 271), [481u32.div_ceil(CANVAS_W / RENDER_W),
        271u32.div_ceil(CANVAS_H / RENDER_H)]);
    let mut q = Quad::rect(image, [0.0, 0.0, 1920.0, 1080.0], [1.0; 4]);
    q.soft = Some(SoftClip {
        inner: [-80.0, -40.0, 80.0, 40.0],
        pivot: [960.0, 540.0],
        rot: 0.0,
        radius: 20.0,
        row: 2,
        texels: 65,
        fill: 0.75,
    });
    let vertices = quad_vertices(&q, [1920.0, 1080.0], [0.5; 2]).unwrap();
    assert_eq!(
        vertices[0].soft,
        [
            [-40.0, -20.0, 40.0, 20.0],
            [480.0, 270.0, 0.0, 1.0],
            [10.0, 2.0, 65.0, 0.25]
        ]
    );
    assert_eq!(vertices[0].pos, [-1.0, 1.0]);
    assert_eq!(vertices[2].pos, [1.0, -1.0]);
}

#[test]
fn scene_upscale_then_native_ui_keeps_capture_size_and_rejects_aliases() {
    let (mut r, control) = setup();
    // A half-logical-size scene target is 480x270 physically, so the scaled copy
    // reject path still has a size mismatch to exercise.
    let scene = r.create_scene_target(CANVAS_W / 2, CANVAS_H / 2, "half scene");
    let baseline = r.device.call(|g| g.available_cdram()).unwrap();
    let canvas = r.create_composite_target(CANVAS_W, CANVAS_H, "canvas");
    assert_eq!(canvas.tex.physical_size(), [960, 540]);
    assert_eq!(canvas.tex.uv_extent(), [1920.0, 1080.0]);
    assert_eq!(baseline - r.device.call(|g| g.available_cdram()).unwrap(), 2 * 1024 * 1024);
    let freeze = r.create_composite_target(CANVAS_W, CANVAS_H, "screen capture");
    let mut enc = r.encoder();
    assert!(r.try_copy_target(&mut enc, &scene, &canvas).is_err(), "scaled copies must be explicit draws");
    assert!(r.try_blit_target(&mut enc, &canvas, &canvas).is_err());
    assert!(enc.commands.is_empty(), "rejected operations do not append partial passes");
    r.try_blit_target(&mut enc, &scene, &canvas).unwrap();
    let glyph = Quad { shade: Shade::Text, ..Quad::rect(r.white.clone(), [20.0, 40.0, 40.0, 40.0], [1.0; 4]) };
    r.try_draw(&mut enc, &canvas, None, &[glyph]).unwrap();
    r.try_copy_target(&mut enc, &canvas, &freeze).unwrap();
    r.try_present(enc, &canvas).unwrap();
    assert_eq!(r.try_read_target(&freeze).unwrap().len(), 960 * 540 * 4);
    let trace = control.borrow();
    let draws: Vec<_> = trace.events.iter().filter_map(|e| match e {
        Event::Draw { shader, blend, vertices, .. } => Some((shader, blend, vertices)), _ => None,
    }).collect();
    assert_eq!(*draws[0].0, EffectShader::Sprite);
    assert_eq!(*draws[0].1, EffectBlend::Opaque);
    assert_eq!(draws[0].2[0].pos, [-1.0, 1.0]);
    assert_eq!(draws[0].2[2].pos, [1.0, -1.0]);
    assert_eq!(*draws[1].0, EffectShader::Text);
    assert!(trace.events.iter().any(|e| matches!(e, Event::Copy { .. })));
}

#[test]
fn vita_fullscreen_is_native_540p_with_original_script_coordinates() {
    let (mut r, control) = setup();
    let target = r.create_scene_target(CANVAS_W, CANVAS_H, "native scene");
    assert_eq!([RENDER_W, RENDER_H], [960, 540]);
    assert_eq!(performance_dimensions(), ([960, 540], [960, 540]));
    assert_eq!(target.tex.uv_extent(), [1920.0, 1080.0]);
    assert_eq!(target.tex.physical_size(), [RENDER_W, RENDER_H]);
    assert_eq!(target.tex.uv_max(), [1.0, 1.0]);
    assert!(control.borrow().events.iter().any(|e| matches!(e,
        Event::Create { size: [RENDER_W, RENDER_H], target: true, .. })));
    let enc = r.encoder();
    r.try_present(enc, &target).unwrap();
    assert!(control.borrow().events.iter().any(|e| matches!(e, Event::Present(_))));
}

#[test]
fn empty_draw_still_clears_and_hidden_frame_submits_without_scanout() {
    let (mut r, control) = setup();
    let target = r.create_target(3, 3, "test");
    r.hidden = true;
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &target, Some([0.1, 0.2, 0.3, 0.4]), &[])
        .unwrap();
    r.try_present(enc, &target).unwrap();
    assert_eq!(commands(&control), ["begin", "end"]);
    assert!(control.borrow().events.iter().any(|e| matches!(
        e,
        Event::Begin {
            clear: Some([0.1, 0.2, 0.3, 0.4]),
            ..
        }
    )));
}

#[test]
fn source_drop_and_encoder_drop_have_bounded_real_ownership() {
    let (mut r, control) = setup();
    let target = r.create_target(2, 2, "test");
    let source = r.upload(1, 1, Upload::Rgba8(&[1, 2, 3, 4]), "source");
    let id = source.native.resident_id().unwrap().0;
    let mut enc = r.encoder();
    r.try_transition(
        &mut enc,
        &target,
        &source,
        &r.white.clone(),
        None,
        0.5,
        128.0,
    )
    .unwrap();
    drop(source);
    assert!(
        !control
            .borrow()
            .events
            .iter()
            .any(|e| matches!(e, Event::Destroy(v) if *v == id))
    );
    r.try_present(enc, &target).unwrap();
    let log = control.borrow();
    let retired = log
        .events
        .iter()
        .position(|e| matches!(e, Event::Destroy(v) if *v == id))
        .unwrap();
    let presented = log
        .events
        .iter()
        .position(|e| matches!(e, Event::Present(_)))
        .unwrap();
    assert!(retired > presented);
    drop(log);
    let mut discarded = r.encoder();
    let q = Quad::rect(r.white.clone(), [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
    r.try_draw(&mut discarded, &target, None, &[q]).unwrap();
    let before = commands(&control);
    drop(discarded);
    assert_eq!(commands(&control), before);
    let last_encoder = r.encoder();
    drop(target);
    drop(r);
    assert!(
        !control
            .borrow()
            .events
            .iter()
            .any(|e| matches!(e, Event::Close))
    );
    drop(last_encoder);
    assert!(matches!(control.borrow().events.last(), Some(Event::Close)));
}

#[test]
fn native_draw_failure_closes_pass_and_propagates_original_error() {
    let (mut r, control) = setup();
    let target = r.create_target(2, 2, "test");
    let mut enc = r.encoder();
    r.try_draw(
        &mut enc,
        &target,
        Some([0.0; 4]),
        &[Quad::rect(r.white.clone(), [0.0, 0.0, 2.0, 2.0], [1.0; 4])],
    )
    .unwrap();
    control.borrow_mut().fail_next_draw = true;
    let err = r.try_present(enc, &target).unwrap_err().to_string();
    assert!(err.contains("injected native draw failure"));
    assert_eq!(control.borrow().active, None);
    assert_eq!(commands(&control), ["begin", "end"]);
}

#[test]
fn unsupported_blocks_truncated_data_regions_and_foreign_resources_are_errors() {
    let (mut r, _) = setup();
    for data in [
        Upload::Bc1(&[0; 8]),
        Upload::Bc3(&[0; 16]),
        Upload::Bc7(&[0; 16]),
    ] {
        assert!(
            r.try_upload(4, 4, data, "bad")
                .err()
                .unwrap()
                .chain()
                .any(|e| e.to_string().contains("unsupported"))
        );
    }
    assert!(
        r.try_upload(2, 2, Upload::Rgba8(&[0; 15]), "short")
            .is_err()
    );
    assert!(r.try_create_target(0, 2, "zero").is_err());
    let writable = r.create_writable(4, 4, true, "glyph");
    assert!(
        r.try_write_region(&writable, [3, 0, 2, 1], 1, &[0; 2])
            .is_err()
    );
    assert!(
        r.try_write_region(&writable, [0, 0, 1, 1], 4, &[0; 4])
            .is_err()
    );
    let (other, _) = setup();
    let target = r.create_target(2, 2, "target");
    let mut encoder = other.encoder();
    assert!(r.try_draw(&mut encoder, &target, None, &[]).is_err());
    let mut encoder = r.encoder();
    assert!(
        r.try_draw(
            &mut encoder,
            &target,
            None,
            &[Quad::rect(
                other.white.clone(),
                [0.0, 0.0, 1.0, 1.0],
                [1.0; 4]
            )]
        )
        .is_err()
    );
    assert!(encoder.commands.is_empty());
}

#[test]
fn r8_atlas_and_exact_targets_are_not_downscaled_scene_targets_are() {
    let (r, control) = setup();
    let atlas = r.create_writable(2048, 2048, true, "glyphs");
    assert_eq!(atlas.physical_size(), [2048, 2048]);
    let exact = r.create_target(1920, 1080, "choice glow");
    assert_eq!(exact.tex.physical_size(), [1920, 1080]);
    let scene = r.create_scene_target(1920, 1080, "canvas");
    assert_eq!([scene.tex.width, scene.tex.height], [1920, 1080]);
    assert_eq!(scene.tex.physical_size(), [RENDER_W, RENDER_H]);
    r.try_write_region(&atlas, [20, 31, 2, 2], 1, &[1, 2, 3, 4])
        .unwrap();
    assert!(control.borrow().events.iter().any(|e| matches!(
        e,
        Event::Update {
            origin: [20, 31],
            size: [2, 2],
            stride: 2,
            ..
        }
    )));
}

#[test]
fn transition_blur_rule_and_alter_keep_bindings_color_space_and_density() {
    let (mut r, control) = setup();
    let a = r.create_scene_target(1920, 1080, "a");
    let b = r.create_scene_target(1920, 1080, "b");
    let mut enc = r.encoder();
    r.try_transition(&mut enc, &b, &a.tex, &r.white.clone(), None, 0.4, 72.0)
        .unwrap();
    r.try_blur(&mut enc, &b.tex, &a, [2.0, -2.0], 3.5, BlurMode::White)
        .unwrap();
    let mut q = Quad::rect(r.white.clone(), [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
    q.rule = Some(RuleMask::new(r.white.clone(), 0.3));
    q.shade = Shade::Text;
    r.try_draw(&mut enc, &b, None, &[q]).unwrap();
    r.try_present(enc, &b).unwrap();
    let log = control.borrow();
    let mut draws = log.events.iter().filter_map(|e| {
        if let Event::Draw {
            shader,
            params,
            textures,
            ..
        } = e
        {
            Some((*shader, *params, *textures))
        } else {
            None
        }
    });
    let trans = draws.next().unwrap();
    assert_eq!(trans.0, EffectShader::Transition);
    assert_eq!(trans.1, [0.4, 576.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let blur = draws.next().unwrap();
    assert_eq!(blur.0, EffectShader::Blur);
    // The blur step is one destination pixel expressed in the 960-wide reference.
    let step = RENDER_W as f32 / 960.0;
    assert_eq!(blur.1, [step, -step, 3.5, 11.0, 2.0, 0.0, 0.0, 0.0]);
    let rule = draws.next().unwrap();
    assert_eq!(rule.0, EffectShader::Rule);
    assert_eq!(rule.1, [0.3, 1024.0, RENDER_W as f32, RENDER_H as f32, 0.0, 0.0, 0.0, 0.0]);
    assert!(trans.2[3].is_some() && blur.2[3].is_some() && rule.2[3].is_some());
    drop(log);
    control.borrow_mut().events.clear();
    let altered = r
        .try_upload_altered(1, 1, Upload::Rgba8(&[10, 20, 30, 255]), true, "alter")
        .unwrap();
    assert!(!altered.native.srgb && !altered.native.render_target);
    assert!(commands(&control).is_empty(), "native image upload has no bake pass");
    let trace = control.borrow();
    assert_eq!(trace.events.len(), 1);
    assert!(matches!(trace.events[0], Event::Create { srgb: false, target: false, .. }));
}

#[test]
fn soft_lut_zero_fills_truncated_rows_and_preserves_nearest_format() {
    let (r, control) = setup();
    r.try_set_soft_lut(&[vec![7, 8], vec![9; SOFT_LUT_W as usize + 5]])
        .unwrap();
    let data = r.device.call(|g| g.read_texture(&r.soft_lut.resident_id().unwrap())).unwrap();
    assert_eq!(&data[..4], &[7, 8, 0, 0]);
    assert!(
        data[SOFT_LUT_W as usize..2 * SOFT_LUT_W as usize]
            .iter()
            .all(|v| *v == 9)
    );
    assert!(data[2 * SOFT_LUT_W as usize..].iter().all(|v| *v == 0));
    assert!(control.borrow().events.iter().any(|e| matches!(
        e,
        Event::Update {
            size: [SOFT_LUT_W, SOFT_LUT_ROWS],
            stride: SOFT_LUT_W,
            ..
        }
    )));
}

#[test]
fn every_simple_shader_and_blend_maps_to_native_variant() {
    let (mut r, control) = setup();
    let target = r.create_target(1, 1, "test");
    let shades = [
        Shade::Sprite,
        Shade::NoAlpha,
        Shade::ForceAlpha,
        Shade::Fill,
        Shade::Text,
        Shade::RimText,
        Shade::Mono,
        Shade::Nega,
    ];
    let expected = [
        EffectShader::Sprite,
        EffectShader::NoAlpha,
        EffectShader::ForceAlpha,
        EffectShader::Fill,
        EffectShader::Text,
        EffectShader::RimText,
        EffectShader::Mono,
        EffectShader::Nega,
    ];
    let blends = [
        Blend::Alpha,
        Blend::Add,
        Blend::Sub,
        Blend::Multiply,
        Blend::Screen,
        Blend::Opaque,
        Blend::Over,
        Blend::Footprint,
        Blend::MaskAlpha,
    ];
    let expected_blends = [
        EffectBlend::Alpha,
        EffectBlend::Add,
        EffectBlend::Sub,
        EffectBlend::Multiply,
        EffectBlend::Screen,
        EffectBlend::Opaque,
        EffectBlend::Over,
        EffectBlend::Footprint,
        EffectBlend::MaskAlpha,
    ];
    let quads: Vec<_> = shades
        .into_iter()
        .map(|shade| {
            let mut q = Quad::rect(r.white.clone(), [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
            q.shade = shade;
            q
        })
        .collect();
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &target, None, &quads).unwrap();
    for blend in blends {
        let mut q = quads[0].clone();
        q.blend = blend;
        r.try_draw(&mut enc, &target, None, &[q]).unwrap();
    }
    r.try_present(enc, &target).unwrap();
    let log = control.borrow();
    let actual: Vec<_> = log
        .events
        .iter()
        .filter_map(|e| {
            if let Event::Draw { shader, blend, .. } = e {
                Some((*shader, *blend))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        actual[..8].iter().map(|v| v.0).collect::<Vec<_>>(),
        expected
    );
    assert_eq!(
        actual[8..].iter().map(|v| v.1).collect::<Vec<_>>(),
        expected_blends
    );
}

#[test]
fn readback_layout_errors_and_frame_budget_fail_without_partial_submission() {
    let (mut r, control) = setup();
    let target = r.create_target(3, 2, "test");
    assert_eq!(r.try_read_target(&target).unwrap().len(), 3 * 2 * 4);
    control.borrow_mut().wrong_readback_length = true;
    assert!(r.try_read_target(&target).is_err());
    let mut enc = r.encoder();
    enc.vertex_bytes = MAX_FRAME_VERTEX_BYTES;
    let q = Quad::rect(r.white.clone(), [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
    assert!(r.try_draw(&mut enc, &target, None, &[q]).is_err());
    assert!(enc.commands.is_empty());
    assert!(commands(&control).is_empty());
}

#[test]
fn native_encoded_output_and_target_levels_are_identity_for_every_byte() {
    for v in 0..=255 {
        assert_eq!(output_level(v), v);
        assert_eq!(target_level(v), v);
    }
}

#[test]
fn r8_ignores_srgb_hints_and_numeric_overflow_never_records_a_partial_pass() {
    let (mut r, control) = setup();
    let altered = r
        .try_upload_altered(1, 1, Upload::R8(&[128]), true, "coverage")
        .unwrap();
    assert!(!altered.native.srgb && !altered.native.render_target);
    assert!(control.borrow().events.iter().any(|e| matches!(
        e,
        Event::Create {
            format: TextureFormat::R8,
            srgb: false,
            ..
        }
    )));
    let target = r.create_target(2, 2, "target");
    let mut enc = r.encoder();
    assert!(
        r.try_blur(
            &mut enc,
            &r.white.clone(),
            &target,
            [1.0, 0.0],
            f32::MAX,
            BlurMode::Uv,
        )
        .is_err()
    );
    assert!(enc.commands.is_empty());
    let q = Quad::rect(r.white.clone(), [f32::MAX, 0.0, 0.0, 1.0], [1.0; 4]);
    assert!(
        r.try_draw(&mut enc, &r.create_target(1, 1, "tiny"), None, &[q])
            .is_err()
    );
    assert!(enc.commands.is_empty());
}

#[test]
fn fully_clipped_draw_still_records_the_clear() {
    let (mut r, _) = setup();
    let target = r.create_target(2, 2, "culled-clear-target");
    let mut q = Quad::rect(r.white.clone(), [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
    q.clip = Some([[3.0, 3.0], [4.0, 3.0], [4.0, 4.0], [3.0, 4.0]]);
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &target, Some([0.25; 4]), &[q]).unwrap();
    // The clear is still recorded; the pass stays open for later draws and is closed
    // by the next non-draw command or by present.
    assert!(matches!(enc.commands.as_slice(),
        [Command::Begin { clear: Some(_), .. }]), "{} commands", enc.commands.len());
}

#[test]
fn visible_ps_copies_before_its_draw_and_keeps_following_quads() {
    let (mut r, _) = setup();
    let target = r.create_target(4, 4, "ps-order-target");
    let mut ps = Quad::rect(r.white.clone(), [0.0, 0.0, 2.0, 2.0], [1.0; 4]);
    ps.blend = Blend::Ps(PsOp::Overlay);
    let normal = Quad::rect(r.white.clone(), [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &target, None, &[ps, normal]).unwrap();
    let kinds: Vec<&str> = enc.commands.iter().map(|c| match c {
        Command::Begin { .. } => "begin",
        Command::End => "end",
        Command::Copy { .. } => "copy",
        Command::Draw { .. } => "draw",
        Command::GroupCut(_) => "group-cut",
    }).collect();
    let copy = kinds.iter().position(|k| *k == "copy").expect("copy recorded");
    let ps_draw = kinds.iter().rposition(|k| *k == "draw").expect("draw recorded");
    assert!(copy < ps_draw, "{kinds:?}");
    assert_eq!(r.backdrop_count(), 1);
    assert_eq!(kinds.iter().filter(|k| **k == "draw").count(), 2, "{kinds:?}");
}

#[test]
fn identical_draws_in_one_run_are_coalesced() {
    let (mut r, control) = setup();
    let target = r.create_scene_target(CANVAS_W, CANVAS_H, "merge-test");
    let a = Quad::rect(r.white.clone(), [0.0, 0.0, 50.0, 50.0], [1.0; 4]);
    let b = Quad::rect(r.white.clone(), [10.0, 10.0, 20.0, 20.0], [1.0; 4]);
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &target, None, &[a, b]).unwrap();
    r.try_present(enc, &target).unwrap();
    // Same shader, blend, textures and haze: one submission carries both quads.
    assert_eq!(commands(&control), ["begin", "draw", "end", "present"]);
    let log = control.borrow();
    let vertices = log.events.iter().find_map(|e| match e {
        Event::Draw { vertices, .. } => Some(vertices.len()),
        _ => None,
    });
    assert_eq!(vertices, Some(12), "two quads of six vertices");
}

fn sparse_test_quad(r: &Renderer) -> Quad {
    let source = r.upload(624, 415, Upload::Rgba8(&vec![127; 624 * 415 * 4]), "verified sparse fixture");
    let source = GpuTexture::with_sparse_coverage(source, SparseCoveragePlan::Img0436);
    Quad { blend: Blend::Ps(PsOp::DodgeAlpha),
        ..Quad::rect(source, [10., 20., 1248., 830.], [0.7, 0.5, 0.3, 0.6]) }
}

#[test]
fn sparse_coverage_single_quad_keeps_one_draw_and_one_snapshot_fallback() {
    for (fetch, capabilities, expected_shader, copies) in [
        (true, 1u64 << 29, EffectShader::PsFetch7, 0),
        (true, 1u64 << 17, EffectShader::PsFetch, 0),
        (true, 0, EffectShader::Ps, 1),
        (false, (1 << 17) | (1 << 29), EffectShader::Ps, 1),
    ] {
        let _options = OptimizationScope::set(knife_perf::optimizations::SPARSE_COVERAGE
            | knife_perf::optimizations::PS_OP7
            | if fetch { knife_perf::optimizations::PS_FETCH } else { 0 });
        let (mut r, control) = setup();
        control.borrow_mut().shader_capabilities = capabilities;
        let q = sparse_test_quad(&r);
        let target = r.create_scene_target(CANVAS_W, CANVAS_H, "sparse target");
        let mut enc = r.encoder();
        r.try_draw(&mut enc, &target, None, &[q]).unwrap();
        assert_eq!(enc.commands.iter().filter(|c| matches!(c, Command::Copy { .. })).count(), copies);
        assert_eq!(enc.commands.iter().filter(|c| matches!(c, Command::Begin { .. })).count(), 1);
        let draws: Vec<_> = enc.commands.iter().filter_map(|c| match c {
            Command::Draw { shader, vertices, .. } => Some((*shader, vertices.len())), _ => None,
        }).collect();
        assert_eq!(draws, [(expected_shader, 68 * 6)], "one layer is one native draw even without fetch");
        r.try_present(enc, &target).unwrap();
        let trace = control.borrow();
        assert_eq!(trace.events.iter().filter(|e| matches!(e, Event::Draw { .. })).count(), 1);
        assert_eq!(trace.events.iter().filter(|e| matches!(e, Event::Copy { .. })).count(), copies);
    }
}

#[test]
fn sparse_coverage_full_uv_affine_vertices_preserve_original_mapping() {
    let _options = OptimizationScope::set(knife_perf::optimizations::SPARSE_COVERAGE);
    let (r, _) = setup();
    let mut q = sparse_test_quad(&r);
    q.pos = [[100., 200.], [1348., 512.], [1140.5, 1342.], [-107.5, 1030.]];
    let vertices = quad_vertices(&q, [1920., 1080.], [0.5; 2]).unwrap();
    assert_eq!(vertices.len(), 68 * 6);
    for v in vertices {
        let expected = [q.pos[0][0] + (q.pos[1][0] - q.pos[0][0]) * v.uv[0]
                + (q.pos[3][0] - q.pos[0][0]) * v.uv[1],
            q.pos[0][1] + (q.pos[1][1] - q.pos[0][1]) * v.uv[0]
                + (q.pos[3][1] - q.pos[0][1]) * v.uv[1]];
        let actual = [(v.pos[0] + 1.) * 960., (1. - v.pos[1]) * 540.];
        assert!((actual[0] - expected[0]).abs() < 0.0003);
        assert!((actual[1] - expected[1]).abs() < 0.0003);
        assert_eq!(v.color, q.color);
    }
}

#[test]
fn sparse_coverage_rejects_mirrored_cropped_warped_and_material_inputs() {
    let _options = OptimizationScope::set(knife_perf::optimizations::SPARSE_COVERAGE);
    let (r, _) = setup();
    let original = sparse_test_quad(&r);
    for kind in 0..12 {
        let mut q = original.clone();
        match kind {
            0 => q.uv = [[1., 0.], [0., 0.], [0., 1.], [1., 1.]],
            1 => q.uv = [[0.25, 0.], [0.75, 0.], [0.75, 1.], [0.25, 1.]],
            2 => q.pos[2][0] += 1.,
            3 => q.clip = Some(q.pos),
            4 => q.rule = Some(RuleMask::new(r.white.clone(), 0.5)),
            5 => q.soft = Some(SoftClip { inner: [0., 0., 2., 2.], pivot: [0., 0.],
                rot: 0., radius: 1., row: 0, texels: 4, fill: 0. }),
            6 => q.haze[0][0] = 0.25,
            7 => q.masked = true,
            8 => q.shade = Shade::NoAlpha,
            9 => q.shade = Shade::Fill,
            10 => q.blend = Blend::Alpha,
            _ => q.color[3] = 0.,
        }
        assert!(quad_vertices(&q, [1920., 1080.], [0.5; 2]).unwrap().len() <= 6, "material {kind}");
    }
    let _disabled = OptimizationScope::set(0);
    assert_eq!(quad_vertices(&original, [1920., 1080.], [0.5; 2]).unwrap().len(), 6);
}

#[test]
fn sparse_coverage_requires_marker_exact_size_and_unmodified_source() {
    let _options = OptimizationScope::set(knife_perf::optimizations::SPARSE_COVERAGE);
    let (r, _) = setup();
    let unmarked = r.upload(624, 415, Upload::Rgba8(&vec![127; 624 * 415 * 4]), "same size without identity");
    let mut q = Quad { blend: Blend::Ps(PsOp::DodgeAlpha),
        ..Quad::rect(unmarked, [0., 0., 1248., 830.], [1.; 4]) };
    assert_eq!(quad_vertices(&q, [1920., 1080.], [0.5; 2]).unwrap().len(), 6);
    let wrong = r.upload(624, 414, Upload::Rgba8(&vec![127; 624 * 414 * 4]), "wrong physical height");
    q.tex = GpuTexture::with_sparse_coverage(wrong, SparseCoveragePlan::Img0436);
    assert_eq!(quad_vertices(&q, [1920., 1080.], [0.5; 2]).unwrap().len(), 6);
    q = sparse_test_quad(&r);
    assert_eq!(quad_vertices(&q, [1920., 1080.], [0.5; 2]).unwrap().len(), 408);
    r.try_write_region(&q.tex, [0, 0, 1, 1], 4, &[255; 4]).unwrap();
    assert_eq!(quad_vertices(&q, [1920., 1080.], [0.5; 2]).unwrap().len(), 6,
        "writing new pixels invalidates the admitted immutable alpha support");
    q.pos[0][0] = f32::NAN;
    assert!(quad_vertices(&q, [1920., 1080.], [0.5; 2]).is_err(),
        "optional coverage must not hide invalid original draw parameters");
}

#[test]
fn ready_gxt_keeps_worker_owner_on_failure_and_releases_after_first_commit() {
    let (mut r, control) = setup();
    let canvas = r.create_target(2, 2, "ready-gxt-canvas");
    let bytes = gxt_fixture([4, 4], 0x8500_0000);
    let calls = Rc::new(Cell::new(0));
    let load = { let calls = calls.clone(); let bytes = bytes.clone(); Rc::new(move || {
        calls.set(calls.get() + 1); Ok(bytes.clone())
    }) };
    let size = bytes.capacity();
    let view = crate::ByteView::owned(bytes);
    let tex = r.defer_gxt_ready([8, 8], [4, 4], view, "ready-test", load, extract_test_gxt).unwrap();
    assert_eq!(r.device.encoded_bytes.get(), size);
    control.borrow_mut().fail_next_compressed_create = true;
    assert!(submit_deferred(&mut r, &canvas, &[tex.clone()]).is_err());
    assert_eq!(calls.get(), 0, "worker payload must avoid archive reload even on retry");
    assert_eq!(r.device.encoded_bytes.get(), size, "failed upload retains CPU owner");
    submit_deferred(&mut r, &canvas, &[tex.clone()]).unwrap();
    assert_eq!(r.device.encoded_bytes.get(), 0, "successful commit releases owner charge");
    assert_eq!(calls.get(), 0);
    submit_deferred(&mut r, &canvas, &[tex.clone()]).unwrap();
    assert_eq!(calls.get(), 0, "resident frame does not reload");
    let id = tex.native.id.borrow_mut().take().unwrap();
    r.device.retire(&id);
    tex.native.release_resident_charge().unwrap();
    submit_deferred(&mut r, &canvas, &[tex]).unwrap();
    assert_eq!(calls.get(), 1, "only a true GPU eviction reloads the locator");
}

#[test]
fn stage_signature_tracks_render_inputs_and_successful_pixel_mutations() {
    let (r, _) = setup();
    let tex = r.create_writable(4, 4, false, "signature pixels");
    let original = Quad::rect(tex.clone(), [0., 0., 4., 4.], [1.; 4]);
    let signature = original.render_key();
    let exact_key = original.render_key();
    let cases: Vec<(&str, Box<dyn Fn(&mut Quad)>)> = vec![
        ("uv", Box::new(|q| q.uv[2][0] = 0.9)),
        ("blend", Box::new(|q| q.blend = Blend::Add)),
        ("shade", Box::new(|q| q.shade = Shade::Nega)),
        ("haze", Box::new(|q| q.haze[0][2] = 0.3)),
        ("clip", Box::new(|q| q.clip = Some(q.pos))),
        ("mask mode", Box::new(|q| q.masked = true)),
        ("soft", Box::new(|q| q.soft = Some(SoftClip { inner: [0., 0., 1., 1.],
            pivot: [0., 0.], rot: 0.2, radius: 2., row: 0, texels: 4, fill: 0.5 }))),
    ];
    for (name, mutate) in cases {
        let mut changed = original.clone(); mutate(&mut changed);
        assert_ne!(signature, changed.render_key(), "{name}");
        assert_ne!(exact_key, changed.render_key(), "exact {name}");
    }
    let mut ruled = original.clone();
    ruled.rule = Some(RuleMask::new(r.white.clone(), 0.5));
    let ruled_signature = ruled.render_key();
    let ruled_key = ruled.render_key();
    ruled.rule.as_mut().unwrap().soft = 7.;
    assert_ne!(ruled_signature, ruled.render_key());
    assert_ne!(ruled_key, ruled.render_key());
    ruled.rule.as_mut().unwrap().soft = 128.;
    ruled.rule.as_mut().unwrap().flip = 1;
    assert_ne!(ruled_signature, ruled.render_key());
    assert_ne!(ruled_key, ruled.render_key());
    assert!(r.try_write_region(&tex, [4, 0, 1, 1], 4, &[255; 4]).is_err());
    assert_eq!(signature, original.render_key(), "rejected update changes no pixels");
    assert_eq!(exact_key, original.render_key(), "rejected update changes no exact key");
    r.try_write_region(&tex, [0, 0, 1, 1], 4, &[255; 4]).unwrap();
    assert_ne!(signature, original.render_key(), "same handle, new pixels");
    assert_ne!(exact_key, original.render_key(), "same handle, new pixel generation");
}

#[test]
fn ps19_fetch_routing_requires_the_actual_entry_capability() {
    assert_eq!(select_ps_fetch(PsOp::Normal, false, true, false, false, false), Some(EffectShader::PsFetch19));
    assert_eq!(select_ps_fetch(PsOp::Normal, true, false, false, false, false), Some(EffectShader::PsFetch));
    assert_eq!(select_ps_fetch(PsOp::Normal, true, true, false, false, false), Some(EffectShader::PsFetch19));
    assert_eq!(select_ps_fetch(PsOp::Normal, false, false, false, false, false), None);
    assert_eq!(select_ps_fetch(PsOp::Add, false, true, false, false, false), None);
    assert_eq!(select_ps_fetch(PsOp::Add, true, true, false, false, false), Some(EffectShader::PsFetch));
}

#[test]
fn ps_specialised_routes_require_capabilities_and_keep_group_fallbacks() {
    assert_eq!(select_ps_fetch(PsOp::HardLight, false, false, true, false, false), Some(EffectShader::PsFetch11));
    assert_eq!(select_ps_fetch(PsOp::Overlay, false, false, false, true, false), Some(EffectShader::PsFetch13));
    assert_eq!(select_ps_fetch(PsOp::HardLight, true, false, false, true, false), Some(EffectShader::PsFetch));
    assert_eq!(select_ps_fetch(PsOp::Overlay, false, true, true, false, false), None);
    assert_eq!(select_ps_fetch(PsOp::Darken, false, false, false, false, true), Some(EffectShader::PsFetch2));
    assert_eq!(select_ps_fetch(PsOp::Darken, true, false, false, false, true), Some(EffectShader::PsFetch2));
    assert_eq!(select_ps_fetch(PsOp::Darken, true, false, false, false, false), Some(EffectShader::PsFetch));
    assert_eq!(select_ps_fetch(PsOp::Darken, false, false, false, false, false), None);
    assert_eq!(select_group_ps_fetch(PsOp::Normal, true, true, true), Some(EffectShader::PsGroup19));
    assert_eq!(select_group_ps_fetch(PsOp::Normal, true, true, false), Some(EffectShader::PsFetch19));
    assert_eq!(select_group_ps_fetch(PsOp::Normal, true, false, false), Some(EffectShader::PsFetch));
    assert_eq!(select_group_ps_fetch(PsOp::Normal, false, false, false), None);
    assert_eq!(select_group_ps_fetch(PsOp::HardLight, true, true, true), Some(EffectShader::PsFetch));
    assert_eq!(select_group_ps_fetch(PsOp::Overlay, false, false, true), None);
    assert_eq!(select_group_ps_fetch(PsOp::Darken, true, false, false), Some(EffectShader::PsFetch));
}

#[test]
fn ps7_fetch_keeps_every_general_source_material_input() {
    let _options = OptimizationScope::set(knife_perf::optimizations::PS_FETCH | (1 << 28));
    let (mut r, control) = setup();
    let target = r.create_target(8, 8, "op7 target");
    let source = r.create_writable(8, 8, false, "op7 source");
    let rule = r.create_writable(8, 8, true, "op7 rule");
    for kind in 0..8 {
        let mut q = Quad { blend: Blend::Ps(PsOp::DodgeAlpha),
            ..Quad::rect(source.clone(), [0., 0., 8., 8.], [0.3, 0.6, 0.9, 0.4]) };
        if matches!(kind, 1 | 7) { q.haze = [[0.2, 0.4, 0.6, 0.25], [0.1, 0.3, 0.5, 0.75]]; }
        if matches!(kind, 2 | 7) { q.soft = Some(SoftClip { inner: [1., 1., 6., 6.],
            pivot: [4., 4.], rot: 0.2, radius: 2., row: 3, texels: 7, fill: 0.3 }); }
        if matches!(kind, 3 | 4 | 7) { q.rule = Some(RuleMask { tex: rule.clone(),
            progress: 0.37, soft: 0.25, flip: 3, invert: true }); }
        if matches!(kind, 4 | 7) { q.masked = true; }
        if kind == 5 { q.shade = Shade::Fill; }
        if kind == 6 { q.shade = Shade::NoAlpha; }
        let mut general = None;
        for capabilities in [1u64 << 17, (1 << 17) | (1 << 29), 1 << 29] {
            control.borrow_mut().shader_capabilities = capabilities;
            control.borrow_mut().events.clear();
            let mut enc = r.encoder();
            r.try_draw(&mut enc, &target, None, &[q.clone()]).unwrap();
            r.try_present(enc, &target).unwrap();
            let trace = control.borrow();
            let (shader, abi) = trace.events.iter().find_map(|event| match event {
                Event::Draw { shader, blend, textures, params, vertices } => Some((*shader as u32,
                    (*blend, *textures, params.map(f32::to_bits), vertices.iter().map(|v|
                        v.pos.into_iter().chain(v.uv).chain(v.color)
                            .chain(v.haze.into_iter().flatten()).chain(v.soft.into_iter().flatten())
                            .map(f32::to_bits).collect::<Vec<_>>()).collect::<Vec<_>>()))),
                _ => None,
            }).unwrap();
            assert_eq!(shader, if capabilities == 1 << 17 { 17 } else { 29 }, "material {kind}");
            assert!(!trace.events.iter().any(|event| matches!(event, Event::Copy { .. })));
            if let Some(expected) = &general { assert_eq!(&abi, expected, "material {kind}"); }
            else { general = Some(abi); }
        }
    }
}

#[test]
fn ps7_fetch_falls_back_by_capability_and_leaves_other_ops_unchanged() {
    let (mut r, control) = setup();
    let target = r.create_target(8, 8, "op7 fallback target");
    for (enabled, op7_enabled, capabilities, op, expected, copied) in [
        (true, true, 1u64 << 29, PsOp::DodgeAlpha, 29, false),
        (true, true, (1 << 29) | (1 << 17), PsOp::DodgeAlpha, 29, false),
        (true, true, 1 << 17, PsOp::DodgeAlpha, 17, false),
        (true, true, 0, PsOp::DodgeAlpha, 14, true),
        (false, true, (1 << 29) | (1 << 17), PsOp::DodgeAlpha, 14, true),
        (true, false, (1 << 29) | (1 << 17), PsOp::DodgeAlpha, 17, false),
        (true, false, 1 << 29, PsOp::DodgeAlpha, 14, true),
        (true, true, 1 << 29, PsOp::Dodge, 14, true),
        (true, true, (1 << 29) | (1 << 17), PsOp::Dodge, 17, false),
        (true, true, (1 << 29) | (1 << 18), PsOp::Normal, 18, false),
    ] {
        let _options = OptimizationScope::set(
            if enabled { knife_perf::optimizations::PS_FETCH } else { 0 }
            | if op7_enabled { 1 << 28 } else { 0 });
        control.borrow_mut().shader_capabilities = capabilities;
        let q = Quad { blend: Blend::Ps(op),
            ..Quad::rect(r.white.clone(), [0., 0., 8., 8.], [1.; 4]) };
        let mut enc = r.encoder();
        r.try_draw(&mut enc, &target, None, &[q]).unwrap();
        assert!(enc.commands.iter().any(|command| matches!(command,
            Command::Draw { shader, .. } if *shader as u32 == expected)), "op={op:?} caps={capabilities:x}");
        assert_eq!(enc.commands.iter().any(|command| matches!(command, Command::Copy { .. })), copied);
    }
}

#[test]
fn ps7_group_fetch_keeps_group_abi_and_independent_normal_priority() {
    let _options = OptimizationScope::set(knife_perf::optimizations::PS_FETCH | (1 << 28));
    let (mut r, control) = setup();
    let stage = r.create_target(8, 8, "op7 group stage");
    let pixel = r.create_target(8, 8, "op7 group pixel");
    let mask = r.create_target(8, 8, "op7 group mask");
    let mut general = None;
    for capabilities in [1u64 << 17, (1 << 17) | (1 << 29), 1 << 29, 0] {
        control.borrow_mut().shader_capabilities = capabilities;
        let mut enc = r.encoder();
        r.try_group_composite(&mut enc, &stage, &pixel, &mask,
            Blend::Ps(PsOp::DodgeAlpha), 0.37).unwrap();
        let (shader, blend, textures, params, vertices) = enc.commands.iter().find_map(|command| match command {
            Command::Draw { shader, blend, textures, params, vertices, .. } => Some((*shader as u32,
                *blend, textures.each_ref().map(|tex| tex.as_ref().map(|tex| Rc::as_ptr(tex) as usize)),
                params.map(f32::to_bits), vertices.iter().map(|v|
                    v.pos.into_iter().chain(v.uv).chain(v.color)
                        .chain(v.haze.into_iter().flatten()).chain(v.soft.into_iter().flatten())
                        .map(f32::to_bits).collect::<Vec<_>>()).collect::<Vec<_>>())),
            _ => None,
        }).unwrap();
        let expected = if capabilities & (1 << 29) != 0 { 29 } else if capabilities != 0 { 17 } else { 14 };
        assert_eq!(shader, expected, "caps={capabilities:x}");
        assert_eq!(params[7], 1.0f32.to_bits());
        assert_eq!(enc.commands.iter().any(|command| matches!(command, Command::Copy { .. })), capabilities == 0);
        if capabilities != 0 {
            let abi = (blend, textures, params, vertices);
            if let Some(expected) = &general { assert_eq!(&abi, expected); } else { general = Some(abi); }
        }
    }
    control.borrow_mut().shader_capabilities = (1 << 17) | (1 << 18) | (1 << 19) | (1 << 29);
    let mut enc = r.encoder();
    r.try_group_composite(&mut enc, &stage, &pixel, &mask, Blend::Ps(PsOp::Normal), 0.37).unwrap();
    assert!(enc.commands.iter().any(|command| matches!(command,
        Command::Draw { shader: EffectShader::PsGroup19, .. })));
    let _disabled = OptimizationScope::set(knife_perf::optimizations::PS_FETCH);
    for (capabilities, expected, copied) in [(1u64 << 29, 14, true), ((1 << 29) | (1 << 17), 17, false)] {
        control.borrow_mut().shader_capabilities = capabilities;
        let mut enc = r.encoder();
        r.try_group_composite(&mut enc, &stage, &pixel, &mask,
            Blend::Ps(PsOp::DodgeAlpha), 0.37).unwrap();
        assert!(enc.commands.iter().any(|command| matches!(command,
            Command::Draw { shader, .. } if *shader as u32 == expected)));
        assert_eq!(enc.commands.iter().any(|command| matches!(command, Command::Copy { .. })), copied);
    }
}

#[test]
fn ps7_fetch_counts_only_executed_op7_draws() {
    let _options = OptimizationScope::set(knife_perf::optimizations::PS_FETCH | (1 << 28));
    let (mut r, control) = setup();
    control.borrow_mut().shader_capabilities = 1 << 29;
    let target = r.create_target(8, 8, "op7 metrics");
    let q = Quad { blend: Blend::Ps(PsOp::DodgeAlpha),
        ..Quad::rect(r.white.clone(), [0., 0., 8., 8.], [1.; 4]) };
    knife_perf::set_enabled(true);
    let before = knife_perf::get(knife_perf::Metric::PsOp7);
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &target, None, &[q]).unwrap();
    assert!(enc.commands.iter().any(|command| matches!(command,
        Command::Draw { shader, .. } if *shader as u32 == 29)));
    assert_eq!(knife_perf::get(knife_perf::Metric::PsOp7).delta(before).calls, 0);
    r.try_present(enc, &target).unwrap();
    assert_eq!(knife_perf::get(knife_perf::Metric::PsOp7).delta(before).calls, 1);
    knife_perf::set_enabled(false);
}

#[test]
fn darken2_recording_uses_only_the_plain_source_and_falls_back_before_omitting_snapshot() {
    let _options = OptimizationScope::set(knife_perf::optimizations::PS_FETCH);
    let (mut r, control) = setup();
    let target = r.create_target(2, 2, "darken target");
    let mut q = Quad::rect(r.white.clone(), [0., 0., 2., 2.], [0.4, 0.5, 0.6, 0.7]);
    q.blend = Blend::Ps(PsOp::Darken);
    for (capabilities, shade, expected, snapshot) in [
        (1u64 << 25, Shade::Sprite, EffectShader::PsFetch2, false),
        ((1 << 25) | (1 << 17), Shade::Sprite, EffectShader::PsFetch2, false),
        ((1 << 25) | (1 << 17), Shade::NoAlpha, EffectShader::PsFetch, false),
        (1 << 25, Shade::Fill, EffectShader::Ps, true),
        (1 << 17, Shade::Sprite, EffectShader::PsFetch, false),
        (0, Shade::Sprite, EffectShader::Ps, true),
    ] {
        control.borrow_mut().shader_capabilities = capabilities;
        q.shade = shade;
        let mut encoder = r.encoder();
        r.try_draw(&mut encoder, &target, None, &[q.clone()]).unwrap();
        assert!(encoder.commands.iter().any(|c| matches!(c,
            Command::Draw { shader, blend: EffectBlend::Opaque, params, .. }
                if *shader == expected && params[0] == 2.0)),
            "caps={capabilities:x} shade={shade:?} expected={expected:?}");
        assert_eq!(encoder.commands.iter().any(|c| matches!(c, Command::Copy { .. })), snapshot);
    }
}

#[test]
fn stage_keys_append_length_and_exact_words_without_replacing_previous_inputs() {
    let (r, _) = setup();
    let mut combined = vec![0x1234];
    let mut expected = combined.clone();
    for mut q in stage_prefix_frame(&r, 0.5) {
        for clip in [None, Some([[1.,2.], [7.,2.], [7.,9.], [1.,9.]])] {
            q.clip = clip;
            let words = q.render_key();
            expected.push(words.len() as u64);
            expected.extend(words);
            q.append_sized_render_key(&mut combined);
        }
    }
    assert_eq!(combined, expected);
}

#[test]
fn opaque_bc1_stage_cover_culls_only_hidden_fixed_blends_and_rechecks_reloads() {
    use knife_perf::optimizations::{STAGE_OPAQUE_COVER, SHADER_SPECIALIZATION};
    let _opts = OptimizationScope::set(STAGE_OPAQUE_COVER | SHADER_SPECIALIZATION);
    let (mut r, control) = setup();
    control.borrow_mut().shader_capabilities = 1 << 22;
    let stage = r.create_scene_target(CANVAS_W, CANVAS_H, "stage");
    let canvas = r.create_composite_target(CANVAS_W, CANVAS_H, "canvas");
    let bytes = gxt_fixture([724, 430], 0x8500_0000);
    let reload = Rc::new(RefCell::new(bytes.clone()));
    let src = r.defer_gxt_altered_reload([1448,860], [724,430], &bytes, "IMG0597",
        { let data = reload.clone(); Rc::new(move || Ok(data.borrow().clone())) }, extract_test_gxt).unwrap();
    let full = [0., 0., CANVAS_W as f32, CANVAS_H as f32];
    let base = Quad::rect(r.white.clone(), full, [0.3,0.4,0.5,1.]);
    let cover = Quad::rect(src.clone(), full, [1.;4]);
    let run = |r: &mut Renderer, target: &RenderTarget, bottom: &Quad, top: &Quad| {
        let mut enc = r.encoder();
        r.try_draw(&mut enc, target, Some([0.,0.,0.,1.]), &[bottom.clone(),top.clone()]).unwrap();
        control.borrow_mut().events.clear();
        r.try_present(enc, target).unwrap();
        control.borrow().events.iter().filter_map(|e| match e {
            Event::Draw { textures, .. } => textures[0], _ => None,
        }).collect::<Vec<_>>()
    };
    let kept = run(&mut r, &stage, &base, &cover);
    assert_eq!(kept, vec![src.native.resident_id().unwrap().0]);
    // A later full cover may hide a previous one; do not stop at the first.
    let other_bytes = gxt_fixture([480, 270], 0x8500_0000);
    let other = r.defer_gxt_altered_reload([960,540], [480,270], &other_bytes, "img0364",
        { let b = other_bytes.clone(); Rc::new(move || Ok(b.clone())) }, extract_test_gxt).unwrap();
    let mut enc = r.encoder();
    let mut top = Quad::rect(other.clone(), full, [1.;4]);
    for v in &mut top.pos { v[0] = v[0] * 1.1 - 10.; v[1] = v[1] * 1.1 - 10.; }
    r.try_draw(&mut enc, &stage, Some([0.,0.,0.,1.]), &[base.clone(),cover.clone(),top]).unwrap();
    control.borrow_mut().events.clear();
    r.try_present(enc, &stage).unwrap();
    let survivors = control.borrow().events.iter().filter_map(|e| match e {
        Event::Draw { textures, .. } => textures[0], _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(survivors, vec![other.native.resident_id().unwrap().0]);
    assert_eq!(run(&mut r, &canvas, &base, &cover).len(), 2);
    let mut partial = cover.clone();
    partial.color[3] = 0.999;
    assert_eq!(run(&mut r, &stage, &base, &partial).len(), 2);
    partial = cover.clone();
    for v in &mut partial.pos { v[0] += 1.; }
    assert_eq!(run(&mut r, &stage, &base, &partial).len(), 2);
    partial = cover.clone();
    partial.shade = Shade::Fill;
    assert_eq!(run(&mut r, &stage, &base, &partial).len(), 2);
    let mut changes_alpha = base.clone();
    changes_alpha.blend = Blend::Over;
    assert_eq!(run(&mut r, &stage, &changes_alpha, &cover).len(), 2);
    { let _off = OptimizationScope::set(SHADER_SPECIALIZATION);
      assert_eq!(run(&mut r, &stage, &base, &cover).len(), 2); }
    // The previous proof must not survive a reload with the same descriptor
    // but a transparent selector in the final backing block.
    evict_deferred(&r.device, &src.native).unwrap();
    *reload.borrow_mut().last_mut().unwrap() = 0xc0;
    assert_eq!(run(&mut r, &stage, &base, &cover).len(), 2);
}

#[test]
fn particle_clip_borrows_trivial_quads_and_preserves_boundary_uvs() {
    use std::borrow::Cow;
    for h in [519., 680.] {
        let clip = [[0., 0.], [1920., 0.], [1920., h], [0., h]];
        for (x, y, borrowed) in [
            (0., 0., true), (610., h-8., true), (800., h+1., true),
            (-9., 1., true), (1921., 400., true), (10., -10., true),
            (-8., 10., false), (10., h, false), (1916., 10., false),
            (500., h-0.25, false), (-1., -1., false),
        ] {
            // Reversed U as a spinning shard flips over.
            let q = [[x,y,1.,0.], [x+8.,y,0.,0.], [x+8.,y+8.,0.,1.], [x,y+8.,1.,1.]];
            let result = clipped_quad(&q, &clip);
            assert_eq!(result.as_ref(), clip_poly(q.to_vec(), &clip));
            assert_eq!(matches!(result, Cow::Borrowed(_)), borrowed, "{x} {y}");
            for other in [[clip[3],clip[2],clip[1],clip[0]], [[0.,0.],[60.,5.],[70.,90.],[0.,80.]], [[0.;2];4]] {
                assert_eq!(clipped_quad(&q, &other).as_ref(), clip_poly(q.to_vec(), &other));
            }
        }
    }
}

#[test]
fn battle_prefix_borrows_idle_scene_only_after_stable_repeated_inputs() {
    let (mut r, control) = setup();
    let stage = r.create_scene_target(CANVAS_W, CANVAS_H, "stage");
    let scene = r.create_scene_target(CANVAS_W, CANVAS_H, "scene");
    let baseline = r.vita_cache_headroom().unwrap();
    let mut memo = stage_prefix::BattlePrefix::default();
    let mut draw = |shift: usize, change: bool, expected: usize| {
        let mut quads = vec![Quad::rect(r.white.clone(), [0.,0.,1920.,1080.], [1.;4]); 10];
        for i in 0..7 { if i % 2 == 1 { quads[i].blend = Blend::Add; } }
        if change { quads[0].color[0] = 0.9; }
        quads[7].pos[0][0] = shift as f32;
        let suffix = quads[7..].iter().map(Quad::render_key).collect::<Vec<_>>();
        let mut enc = r.encoder();
        let n = memo.apply(&mut r, &mut enc, &stage, &scene, [0.,0.,0.,1.], &mut quads);
        assert_eq!(n,expected);
        if n != 0 {
            assert!(Arc::ptr_eq(&quads[0].tex,&scene.tex));
            assert_eq!(quads[1..].iter().map(Quad::render_key).collect::<Vec<_>>(),suffix);
            assert_eq!(enc.commands.is_empty(),shift==3);
        }
        r.try_draw(&mut enc,&stage,Some([0.,0.,0.,1.]),&quads).unwrap();
        control.borrow_mut().events.clear();
        r.try_present(enc,&stage).unwrap();
        assert_eq!(r.vita_cache_headroom().unwrap(),baseline);
        control.borrow().events.iter().filter(|e| matches!(e, Event::Draw{..})).count()
    };
    let old = draw(0,false,0);
    draw(1,false,0);
    draw(2,false,7);
    assert!(draw(3,false,7) < old);
    scene.tex.native.changed();
    draw(4,false,7); // a different scene writer forces an actual rebuild
    draw(5,true,0);
}

#[test]
fn zero_budget_skips_prefix_and_ring_planning_even_with_profiling() {
    use knife_perf::memory_budget::{GPU_STAGE_PREFIX_BYTES, GPU_TARGET_RING_BYTES};
    if GPU_STAGE_PREFIX_BYTES != 0 || GPU_TARGET_RING_BYTES != 0 { return; }
    let _options = OptimizationScope::set(knife_perf::optimizations::IMPLEMENTED);
    let (mut r, _) = setup();
    let mut target = r.create_scene_target(CANVAS_W, CANVAS_H, "stage");
    let mut cache = stage_prefix::Cache::default();
    let mut ring = producer_reuse::Ring::default();
    let mut enc = r.encoder();
    let metrics = [Metric::StagePrefixBypass, Metric::StagePrefixMiss, Metric::TargetRingBypass];
    let before = metrics.map(knife_perf::get);
    let previous = knife_perf::enabled();
    knife_perf::set_enabled(true);
    for shift in 0..3 {
        let mut quads = stage_prefix_frame(&r, shift as f32);
        assert!(!cache.apply_to_run(&mut r, &mut enc, &target, [0.,0.,0.,1.], &mut quads, true));
        ring.rotate(&r, &enc, &mut target, &quads, 1);
    }
    knife_perf::set_enabled(previous);
    for (metric, old) in metrics.into_iter().zip(before) {
        assert_eq!(knife_perf::get(metric).delta(old).calls, 0, "{metric:?}");
    }
    assert!(enc.commands.is_empty());
}

fn stage_prefix_frame(r: &Renderer, shift: f32) -> Vec<Quad> {
    let full = [0., 0., CANVAS_W as f32, CANVAS_H as f32];
    let mut quads = [Blend::Alpha, Blend::Ps(PsOp::Overlay), Blend::Ps(PsOp::HardLight),
        Blend::Ps(PsOp::Overlay), Blend::Ps(PsOp::Darken)].into_iter()
        .map(|blend| Quad { blend, ..Quad::rect(r.white.clone(), full, [0.4, 0.6, 0.8, 0.7]) })
        .collect::<Vec<_>>();
    for position in &mut quads[2].pos { position[0] += shift; }
    quads
}

// Stable Tsukihime deliberately gives this optional cache zero bytes. Exercise
// the real bypass repeatedly, preserving every source draw and owner.
fn verify_disabled_prefix(r: &mut Renderer, stage: &RenderTarget) -> bool {
    if knife_perf::memory_budget::GPU_STAGE_PREFIX_BYTES != 0 { return false; }
    let mut cache = stage_prefix::Cache::default();
    let headroom = r.vita_cache_headroom().unwrap();
    for shift in 0..16 {
        let mut frame = stage_prefix_frame(r, shift as f32);
        let original = frame.iter().map(Quad::render_key).collect::<Vec<_>>();
        let mut enc = r.encoder();
        assert!(!cache.apply(r, &mut enc, stage, [0.,0.,0.,1.], &mut frame));
        assert_eq!(cache.bytes(), 0);
        assert!(enc.commands.is_empty());
        assert_eq!(frame.iter().map(Quad::render_key).collect::<Vec<_>>(), original);
    }
    assert_eq!(r.vita_cache_headroom().unwrap(), headroom);
    true
}

#[test]
fn stage_prefix_build_and_hit_preserve_clear_and_destination_dependent_suffix_order() {
    let _options = OptimizationScope::set(knife_perf::optimizations::PS_FETCH);
    let (mut r, control) = setup();
    control.borrow_mut().shader_capabilities = (1 << 20) | (1 << 21) | (1 << 25);
    let stage = r.create_scene_target(CANVAS_W, CANVAS_H, "prefix stage");
    if verify_disabled_prefix(&mut r, &stage) { return; }
    let clear = [0.2, 0.3, 0.4, 1.0];
    let mut cache = stage_prefix::Cache::default();
    let mut first = stage_prefix_frame(&r, 0.);
    let original = first.iter().map(Quad::render_key).collect::<Vec<_>>();
    let mut enc = r.encoder();
    assert!(!cache.apply(&mut r, &mut enc, &stage, clear, &mut first));
    assert!(enc.commands.is_empty() && cache.bytes() == 0);
    assert_eq!(first.iter().map(Quad::render_key).collect::<Vec<_>>(), original);

    let mut second = stage_prefix_frame(&r, 1.);
    let suffix = second[2..].iter().map(Quad::render_key).collect::<Vec<_>>();
    assert!(cache.apply(&mut r, &mut enc, &stage, clear, &mut second));
    assert_eq!(second.len(), 4);
    assert_eq!(second[1..].iter().map(Quad::render_key).collect::<Vec<_>>(), suffix);
    assert_eq!((second[0].shade, second[0].blend, second[0].color),
        (Shade::NoAlpha, Blend::Opaque, [1.; 4]));
    assert_eq!(second[0].tex.physical_size(), stage.tex.physical_size());
    let cached = second[0].tex.clone();
    assert!(enc.commands.iter().any(|c| matches!(c, Command::Begin { target, clear: Some(c), .. }
        if Rc::ptr_eq(target, &cached.native) && *c == clear)));
    let producer = enc.commands.iter().filter_map(|c| match c {
        Command::Draw { shader, .. } => Some(*shader), _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(producer, [EffectShader::Sprite, EffectShader::PsFetch13]);
    r.try_draw(&mut enc, &stage, Some(clear), &second).unwrap();
    let commands = std::mem::take(&mut enc.commands);
    let stage_begin = commands.iter().position(|c| matches!(c, Command::Begin { target, .. }
        if Rc::ptr_eq(target, &stage.tex.native))).unwrap();
    let suffix_draws = commands[stage_begin..].iter().filter_map(|c| match c {
        Command::Draw { shader, .. } => Some(*shader), _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(suffix_draws, [EffectShader::NoAlpha, EffectShader::PsFetch11,
        EffectShader::PsFetch13, EffectShader::PsFetch2]);

    let mut third = stage_prefix_frame(&r, 2.);
    let mut hit_enc = r.encoder();
    assert!(cache.apply(&mut r, &mut hit_enc, &stage, clear, &mut third));
    assert!(Arc::ptr_eq(&third[0].tex, &cached));
    assert!(hit_enc.commands.is_empty(), "a hit must not rebuild the prefix");
    assert_eq!(third[1].blend, Blend::Ps(PsOp::HardLight));
    assert_eq!(third[2].blend, Blend::Ps(PsOp::Overlay));
    assert_eq!(third[3].blend, Blend::Ps(PsOp::Darken));
}

#[test]
fn stage_prefix_cached_version_source_generation_and_clear_changes_invalidate() {
    let _options = OptimizationScope::set(knife_perf::optimizations::PS_FETCH);
    let (mut r, control) = setup();
    control.borrow_mut().shader_capabilities = 1 << 21;
    let stage = r.create_scene_target(CANVAS_W, CANVAS_H, "prefix invalidation stage");
    if verify_disabled_prefix(&mut r, &stage) { return; }
    let mut cache = stage_prefix::Cache::default();
    let clear = [0., 0., 0., 1.];
    for shift in [0., 1.] {
        let mut enc = r.encoder();
        let mut frame = stage_prefix_frame(&r, shift);
        cache.apply(&mut r, &mut enc, &stage, clear, &mut frame);
    }
    let mut quads = stage_prefix_frame(&r, 2.);
    let mut enc = r.encoder();
    assert!(cache.apply(&mut r, &mut enc, &stage, clear, &mut quads));
    assert!(enc.commands.is_empty());
    let cached_target = RenderTarget { tex: quads[0].tex.clone() };
    let before = cached_target.tex.render_identity();
    let mut mutation = r.encoder();
    r.try_draw(&mut mutation, &cached_target, Some([1.; 4]), &[]).unwrap();
    assert_ne!(before, cached_target.tex.render_identity());
    let mut mutated = stage_prefix_frame(&r, 3.);
    assert!(cache.apply(&mut r, &mut enc, &stage, clear, &mut mutated));
    assert!(enc.commands.iter().any(|c| matches!(c, Command::Draw { .. })),
        "externally changed cached pixels require rebuilding");
    let mut changed_clear = stage_prefix_frame(&r, 4.);
    let new_clear = [1., 1., 1., 1.];
    let mut enc = r.encoder();
    assert!(cache.apply(&mut r, &mut enc, &stage, new_clear, &mut changed_clear));
    assert!(enc.commands.iter().any(|c| matches!(c, Command::Begin { clear: Some(c), .. }
        if *c == new_clear)));
    r.try_write_region(&r.white, [0, 0, 1, 1], 4, &[1, 2, 3, 255]).unwrap();
    let mut new_source = stage_prefix_frame(&r, 5.);
    let mut enc = r.encoder();
    assert!(!cache.apply(&mut r, &mut enc, &stage, new_clear, &mut new_source));
    assert!(enc.commands.is_empty(), "changed source must not reuse the old prefix");
    let mut settled_source = stage_prefix_frame(&r, 6.);
    assert!(cache.apply(&mut r, &mut enc, &stage, new_clear, &mut settled_source));
    assert!(enc.commands.iter().any(|c| matches!(c, Command::Draw { .. })));
}

#[test]
fn stage_prefix_accepts_live_suffix_but_rejects_unsafe_prefixes() {
    let (mut r, _) = setup();
    let stage = r.create_scene_target(CANVAS_W, CANVAS_H, "prefix alias stage");
    let other = r.create_scene_target(CANVAS_W, CANVAS_H, "prefix live source");
    for kind in 0..5 {
        let mut cache = stage_prefix::Cache::default();
        for shift in [0., 1.] {
            let mut quads = stage_prefix_frame(&r, shift);
            let mut clear = [0., 0., 0., 1.];
            match kind {
                0 => quads[0].tex = stage.tex.clone(),
                1 => quads[4].tex = other.tex.clone(),
                2 => quads[0].blend = Blend::Over,
                3 => clear[3] = 0.,
                _ => quads[1].masked = true,
            }
            let original = quads.iter().map(Quad::render_key).collect::<Vec<_>>();
            let mut enc = r.encoder();
            let reused = cache.apply(&mut r, &mut enc, &stage, clear, &mut quads);
            if kind == 1 && shift == 1. && knife_perf::memory_budget::GPU_STAGE_PREFIX_BYTES != 0 {
                assert!(reused && cache.bytes() > 0);
                assert_eq!(quads[1..].iter().map(Quad::render_key).collect::<Vec<_>>(), original[2..]);
            } else {
                assert!(!reused && enc.commands.is_empty() && cache.bytes() == 0);
                assert_eq!(quads.iter().map(Quad::render_key).collect::<Vec<_>>(), original);
            }
        }
    }
}

#[test]
fn stage_prefix_pressure_bypass_and_trim_keep_recorded_texture_ownership_safe() {
    let _options = OptimizationScope::set(knife_perf::optimizations::PS_FETCH);
    let (mut r, control) = setup();
    control.borrow_mut().shader_capabilities = (1 << 20) | (1 << 21) | (1 << 25);
    let stage = r.create_scene_target(CANVAS_W, CANVAS_H, "prefix pressure stage");
    if verify_disabled_prefix(&mut r, &stage) { return; }
    let mut cache = stage_prefix::Cache::default();
    let mut first = stage_prefix_frame(&r, 0.);
    let mut first_enc = r.encoder();
    assert!(!cache.apply(&mut r, &mut first_enc, &stage, [0., 0., 0., 1.], &mut first));
    let available = r.vita_cache_headroom().unwrap();
    control.borrow_mut().external_cdram_bytes = available - 1024 * 1024;
    let mut pressure = stage_prefix_frame(&r, 1.);
    let mut enc = r.encoder();
    assert!(!cache.apply(&mut r, &mut enc, &stage, [0., 0., 0., 1.], &mut pressure));
    assert!(enc.commands.is_empty() && cache.bytes() == 0 && pressure.len() == 5);
    control.borrow_mut().external_cdram_bytes = 0;
    let mut ready = Vec::new();
    for shift in 2..=5 {
        ready = stage_prefix_frame(&r, shift as f32);
        let admitted = cache.apply(&mut r, &mut enc, &stage, [0., 0., 0., 1.], &mut ready);
        assert_eq!(admitted, shift == 5, "bounded retry avoids repeated pressure churn");
    }
    let id = ready[0].tex.native.resident_id().unwrap().0;
    r.try_draw(&mut enc, &stage, Some([0., 0., 0., 1.]), &ready).unwrap();
    drop(ready);
    cache.clear();
    assert!(!control.borrow().events.iter().any(|e| matches!(e, Event::Destroy(v) if *v == id)));
    r.try_present(enc, &stage).unwrap();
    assert!(control.borrow().events.iter().any(|e| matches!(e, Event::Destroy(v) if *v == id)));
}

#[test]
fn optional_gpu_cache_admission_preserves_the_profile_spare_and_pinned_residency() {
    let _options = OptimizationScope::set(knife_perf::optimizations::PS_FETCH);
    let (mut r, control) = setup();
    let stage = r.create_scene_target(CANVAS_W, CANVAS_H, "optional admission stage");
    let bytes = gxt_fixture([4,4], 0x8500_0000);
    let images: Vec<_> = (0..11).map(|_| defer_test_gxt(&r, &bytes, {
        let bytes=bytes.clone();Rc::new(move||Ok(bytes.clone()))
    }).unwrap()).collect();
    submit_deferred(&mut r, &stage, &images).unwrap();
    submit_deferred(&mut r, &stage, &images[..1]).unwrap(); // latest submitted hot set
    let mut enc = r.encoder();
    let full=[0.,0.,CANVAS_W as f32,CANVAS_H as f32];
    r.try_draw(&mut enc,&stage,None,&[Quad::rect(images[2].clone(),full,[1.;4])]).unwrap();
    let upcoming=[Quad::rect(images[1].clone(),full,[1.;4])];
    let available=r.vita_cache_headroom().unwrap();
    control.borrow_mut().external_cdram_bytes=available-knife_perf::memory_budget::GPU_CACHE_SPARE_BYTES;
    let charge=r.vita_target_allocation_bytes(&stage).unwrap();
    assert!(r.vita_prepare_cache_allocation(&enc,&upcoming,charge).unwrap());
    for source in &images[..3] { assert!(source.native.resident_id().is_ok()); }
    let evicted=images[3..].iter().filter(|source| source.native.resident_id().is_err()).count();
    assert!(evicted>0 && evicted<=8);
    let _prefix=r.try_create_scene_target(CANVAS_W,CANVAS_H,"admitted prefix").unwrap();
    assert!(r.vita_cache_headroom().unwrap()>=knife_perf::memory_budget::GPU_CACHE_SPARE_BYTES);
    assert!(r.vita_cache_headroom().unwrap()<knife_perf::memory_budget::GPU_PRESSURE_HEADROOM,
        "the duplicate 8MiB internal gate must not block this bounded cache");
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum QuantizedSurface {
    External(usize),
    Clear([u32;4]),
    Draw { previous:Box<QuantizedSurface>, shader:u32, blend:u32,
        inputs:[Option<Box<QuantizedSurface>>;4], params:[u32;8], vertices:Vec<u32> },
}
/// A structural pixel-operation oracle: each real Draw is a separate UCHAR4
/// quantization node. Resolve sampled RTs to their contents at that exact draw,
/// so changing order, dropping a clear/mask or overwriting a retained producer
/// changes the graph. EndScene stores the already quantized target unchanged.
fn quantized_graph(commands:&[Command], state:&mut HashMap<usize,QuantizedSurface>) {
    let mut target=None;
    for c in commands {
        match c {
            Command::Begin {target:t,clear,..}=>{
                let id=Rc::as_ptr(t)as usize;target=Some(id);
                if let Some(clear)=clear {state.insert(id,QuantizedSurface::Clear(clear.map(f32::to_bits)));}
            }
            Command::End=>target=None,
            Command::GroupCut(_)=>{},
            Command::Copy {..}=>panic!("eligible native-fetch path must need no snapshot copies"),
            Command::Draw {vertices,shader,blend,textures,params,..}=>{
                let id=target.expect("draw owns an open target");
                let inputs=textures.each_ref().map(|t|t.as_ref().map(|t|{
                    let id=Rc::as_ptr(t)as usize;
                    Box::new(state.get(&id).cloned().unwrap_or(QuantizedSurface::External(id)))
                }));
                let words=vertices.iter().flat_map(|v|v.pos.iter().chain(v.uv.iter())
                    .chain(v.color.iter()).chain(v.haze.iter().flatten()).chain(v.soft.iter().flatten()))
                    .map(|v|v.to_bits()).collect();
                let old=state.remove(&id).unwrap_or(QuantizedSurface::External(id));
                state.insert(id,QuantizedSurface::Draw {previous:Box::new(old),shader:*shader as u32,
                    blend:*blend as u32,inputs,params:params.map(f32::to_bits),vertices:words});
            }
        }
    }
}

fn battle_frame(r: &Renderer, groups: usize, phase: f32, moving: usize) -> Vec<group_batch::Draw> {
    use group_batch::Draw::*;
    let full = [0., 0., 128., 128.];
    let mut draws = Vec::new();
    for i in 0..groups {
        let q = Quad::rect(r.white.clone(), full, [1.; 4]);
        let mut px = q.clone();
        px.color[0] = if i == moving { phase } else { 0.5 };
        let mask = Quad::rect(r.white.clone(), [8. + i as f32, 8., 32., 32.], [1.; 4]);
        draws.extend([Stage(q), Mask { quad: mask, clear: true }, Pixel { quad: px, clear: true },
            Composite { blend: Blend::Alpha, alpha: 0.8 }]);
    }
    draws.push(Stage(Quad::rect(r.white.clone(), full, [phase; 4])));
    draws
}

#[test]
fn battle_groups_reuse_only_the_stable_prefix_and_keep_the_final_pair() {
    use knife_perf::optimizations as opt;
    let _opts = OptimizationScope::set(opt::GROUP_FUSED | opt::PRODUCER_REUSE | opt::GROUP_MASK_CLIP);
    for (groups, moving) in [(2, 1), (4, 1), (4, 4), (4, 0)] {
        let (mut r, control) = setup();
        control.borrow_mut().shader_capabilities = 1 << 15;
        let [stage, scratch, a, b] = ["stage", "scene", "pixel", "mask"].map(|n|r.create_target(128,128,n));
        let mut pair = [a,b];
        let mut cache = group_cache::Cache::default();
        let mut battle = group_batch::Battle::default();
        for tick in 0..6 {
            let mut enc = r.encoder();
            cache.begin_frame();
            if tick == 3 { scratch.tex.native.changed(); }
            if tick == 4 { pair[0].tex.native.changed(); }
            let before = pair.each_ref().map(|t|t.tex.render_identity());
            let frame = battle_frame(&r, groups, 0.1 * (tick + 1) as f32, moving);
            let stats = battle.render(&mut r, &mut enc, &stage, &mut pair, &scratch, &mut cache,
                [0.,0.,0.,1.], frame).unwrap();
            let expected = if tick < 2 || tick == 3 || (tick == 4 && moving == groups) { 0 } else { moving };
            assert_eq!(stats.reused, expected, "tick {tick}, moving {moving}");
            let composites = enc.commands.iter().filter(|c| matches!(c, Command::Draw { shader: EffectShader::GroupComposite, .. })).count();
            assert_eq!(composites, groups - expected);
            assert_eq!(stats.clipped, (groups - expected).saturating_sub(1));
            assert_eq!(pair.each_ref().map(|t|t.tex.render_identity()) == before, expected == groups);
            let last_color = enc.commands.iter().rev().find_map(|cmd| match cmd {
                Command::Draw { vertices, .. } => Some(vertices.last().unwrap().color), _ => None,
            });
            assert_eq!(last_color, Some([0.1 * (tick + 1) as f32; 4]));
            r.try_present(enc, &stage).unwrap();
        }
    }
}

#[test]
fn battle_groups_reject_feedback_inheritance_tail_and_unavailable_fusion_before_writes() {
    use group_batch::Draw::*;
    use knife_perf::optimizations as opt;
    let _opts = OptimizationScope::set(opt::GROUP_FUSED | opt::PRODUCER_REUSE);
    let (mut r, control) = setup();
    let [stage, scratch, a, b] = ["stage", "scene", "pixel", "mask"].map(|n|r.create_target(128,128,n));
    let mut pair = [a,b];
    for case in 0..6 {
        control.borrow_mut().shader_capabilities = if case == 5 { 0 } else { 1 << 15 };
        let mut enc = r.encoder();
        let mut frame = battle_frame(&r, 2, 1., 1);
        match case {
            0 => if let Pixel { clear, .. } = &mut frame[6] { *clear = false; },
            1 => if let Stage(q) = &mut frame[0] { q.tex = scratch.tex.clone(); },
            2 => if let Mask { quad, .. } = &mut frame[1] { quad.rule = Some(RuleMask::new(pair[0].tex.clone(), 0.5)); },
            3 => frame.push(Pixel { quad: Quad::rect(r.white.clone(), [0.;4], [1.;4]), clear: true }),
            4 => if let Composite { blend, .. } = &mut frame[7] { *blend = Blend::Sub; },
            _ => (),
        }
        assert!(group_batch::Battle::default().render(&mut r, &mut enc, &stage, &mut pair, &scratch,
            &mut group_cache::Cache::default(), [0.,0.,0.,1.], frame).is_none());
        assert!(enc.commands.is_empty());
    }
}

#[test]
fn battle_groups_match_original_stage_and_inherited_pair_through_motion_and_recovery() {
    use knife_perf::optimizations as opt;
    let _opts = OptimizationScope::set(opt::GROUP_FUSED | opt::PRODUCER_REUSE | opt::GROUP_BOUNDS);
    for groups in [2, 4] {
        let (mut r, control) = setup();
        control.borrow_mut().shader_capabilities = 1 << 15;
        let [old, stage, scene, x, y, a, b] = ["old", "stage", "scene", "x", "y", "a", "b"]
            .map(|n| r.create_scene_target(128, 128, n));
        let original = [x,y];
        let mut pair = [a,b];
        let mut cache = group_cache::Cache::default();
        let mut battle = group_batch::Battle::default();
        let mut expected = HashMap::new();
        let mut observed = HashMap::new();
        let id = |t: &RenderTarget| t.tex.render_identity().0;
        let source = r.create_target(128, 128, "changing source");
        for tick in 0..10 {
            if tick == 4 { source.tex.native.changed(); }
            let frame = |r: &Renderer| {
                let mut v = battle_frame(r, groups, (tick+1) as f32 * 0.05, if tick < 3 { 1 } else { groups });
                if let group_batch::Draw::Stage(q) = &mut v[0] { q.tex = source.tex.clone(); }
                v
            };
            let mut baseline = r.encoder();
            let draws = frame(&r);
            record_original_group_stream(&mut r, &mut baseline, &old, &original, &scene, draws);
            quantized_graph(&baseline.commands, &mut expected);
            let baseline_passes = baseline.vita_recorded_passes();
            r.try_present(baseline, &old).unwrap();
            cache.begin_frame();
            let mut enc = r.encoder();
            let draws = frame(&r);
            let stats = battle.render(&mut r, &mut enc, &stage, &mut pair, &scene, &mut cache,
                [0.,0.,0.,1.], draws).unwrap();
            if tick == 4 || tick == 6 { assert_eq!(stats.reused, 0); }
            if tick == 5 { drop(enc); continue; } // cancelled build must not be reused
            let mut start = 0;
            for (i, cmd) in enc.commands.iter().enumerate() {
                if let Command::Copy { src, dst, .. } = cmd {
                    quantized_graph(&enc.commands[start..i], &mut observed);
                    let contents = observed[&(Rc::as_ptr(src) as usize)].clone();
                    observed.insert(Rc::as_ptr(dst) as usize, contents);
                    start = i+1;
                }
            }
            quantized_graph(&enc.commands[start..], &mut observed);
            for (left, right) in [(&old, &stage), (&original[0], &pair[0]), (&original[1], &pair[1])] {
                assert_eq!(expected[&id(left)], observed[&id(right)], "groups={groups} tick={tick}");
            }
            if tick == 9 {
                assert_eq!(stats.reused, groups);
                assert_eq!((baseline_passes, enc.vita_recorded_passes()), (3*groups, 2));
            }
            r.try_present(enc, &stage).unwrap();
        }
    }
}

#[test]
fn battle_independent_pixels_survive_motion_but_not_changed_inputs_or_writes() {
    use knife_perf::optimizations as opt;
    use group_batch::Draw::*;
    let _opts = OptimizationScope::set(opt::GROUP_FUSED | opt::PRODUCER_REUSE | opt::GROUP_BOUNDS);
    for groups in [2, 4] {
        let (mut r, control) = setup();
        control.borrow_mut().shader_capabilities = 1 << 15;
        let [stage, scene, a, b, input] = ["stage", "scene", "pixel", "mask", "input"]
            .map(|name| r.create_scene_target(1920,1080,name));
        let mut pair = [a,b];
        let mut cache = group_cache::Cache::default();
        let mut battle = group_batch::Battle::default();
        for tick in 0..7 {
            let mut enc = r.encoder();
            cache.begin_frame();
            if tick == 2 { input.tex.native.changed(); }
            if tick == 4 {
                let target = if groups == 2 { &pair[0] } else { &scene };
                target.tex.native.changed();
            }
            let before = pair[0].tex.render_identity();
            let phase = (tick + 1) as f32 * 0.1;
            let mut draws = battle_frame(&r, groups, phase, 0);
            let fixed = if groups == 2 { 1 } else { 0 };
            for i in 0..groups {
                if let Pixel { quad, .. } = &mut draws[4*i+2] {
                    if i == fixed { quad.tex = input.tex.clone(); quad.color[0] = 1.; }
                    else { quad.color[0] = phase; }
                }
            }
            if let Composite { alpha, .. } = &mut draws[3] { *alpha = phase; }
            if let Mask { quad, .. } = &mut draws[1] { quad.color[3] = phase; }
            let stats = battle.render(&mut r, &mut enc, &stage, &mut pair, &scene, &mut cache,
                [0.,0.,0.,1.], draws).unwrap();
            let hits = usize::from(!matches!(tick,0|2|4));
            let paints = enc.commands.iter().filter(|c| matches!(c, Command::Draw { textures, .. }
                if textures[0].as_ref().is_some_and(|s|Rc::ptr_eq(s, &input.tex.native)))).count();
            assert_eq!(paints, 1-hits, "independent group {fixed}, tick {tick}");
            assert_eq!(stats.reused, 0, "the dynamic stage must still be composited");
            assert_eq!(enc.commands.iter().filter(|c|matches!(c, Command::Draw { shader:EffectShader::GroupComposite, .. })).count(), groups);
            assert_eq!(pair[0].tex.render_identity() == before, groups == 2 && hits == 1);
            if tick > 0 { assert!(cache.frame_mask_hits >= 1, "keep final mask despite moving inputs"); }
            assert!(cache.bytes() <= knife_perf::memory_budget::GPU_GROUP_BYTES);
            r.try_present(enc, &stage).unwrap();
        }
    }
}

#[test]
fn moving_double_group_with_warm_masks_needs_one_stage_pass() {
    use knife_perf::optimizations as opt;
    let _opts = OptimizationScope::set(opt::GROUP_FUSED | opt::PRODUCER_REUSE | opt::GROUP_BOUNDS);
    let (mut r, control) = setup();
    control.borrow_mut().shader_capabilities = 1 << 15;
    let [stage, scene, x, y, a, b, old] = ["stage", "scene", "x", "y", "pixel", "mask", "old"]
        .map(|name| r.create_scene_target(1920,1080,name));
    let original = [x,y];
    let mut pair = [a,b];
    let mut cache = group_cache::Cache::default();
    let mut battle = group_batch::Battle::default();
    let mut expected = HashMap::new();
    let mut actual = HashMap::new();
    for tick in 1..5 {
        cache.begin_frame();
        let frame = |r: &Renderer| {
            let mut draws = battle_frame(r, 2, tick as f32 * 0.1, 0);
            if let group_batch::Draw::Pixel {quad,..} = &mut draws[6] { quad.color[1] = tick as f32 * 0.1; }
            draws
        };
        let mut baseline = r.encoder();
        let draws = frame(&r);
        record_original_group_stream(&mut r,&mut baseline,&old,&original,&scene,draws);
        quantized_graph(&baseline.commands, &mut expected);
        r.try_present(baseline, &old).unwrap();
        let mut enc = r.encoder();
        let draws = frame(&r);
        battle.render(&mut r,&mut enc,&stage,&mut pair,&scene,&mut cache,[0.,0.,0.,1.],draws).unwrap();
        quantized_graph(&enc.commands, &mut actual);
        for (left,right) in [(&old,&stage),(&original[0],&pair[0]),(&original[1],&pair[1])] {
            assert_eq!(expected[&left.tex.render_identity().0], actual[&right.tex.render_identity().0]);
        }
        if tick >= 2 {
            assert_eq!(cache.frame_mask_hits,2);
            assert_eq!(r.vita_target_passes(&enc,&stage).unwrap(),1);
            assert_eq!(enc.vita_recorded_passes(),3);
        }
        r.try_present(enc,&stage).unwrap();
    }
}

fn group_batch_frame(r:&Renderer,phase:f32)->Vec<group_batch::Draw> {
    let full=[0.,0.,CANVAS_W as f32,CANVAS_H as f32];
    let mut out=Vec::new();
    for group in 0..3 {
        let color=[0.21+group as f32*0.07,0.43,0.68,0.49];
        let stage=Quad {blend:Blend::Ps(PsOp::Normal),
            ..Quad::rect(r.white.clone(),full,color)};
        out.push(group_batch::Draw::Stage(stage));
        let mut pixel=Quad {shade:Shade::NoAlpha,blend:Blend::Ps(PsOp::Normal),
            ..Quad::rect(r.white.clone(),full,color)};
        pixel.color[0]+=phase*(group+1)as f32*0.01;
        out.push(group_batch::Draw::Pixel {quad:pixel,clear:true});
        let mut mask=Quad::rect(r.white.clone(),full,[0.31,0.53,0.77,0.61]);
        mask.blend=Blend::Over;
        mask.color[3]+=group as f32*0.04;
        out.push(group_batch::Draw::Mask {quad:mask,clear:true});
        out.push(group_batch::Draw::Composite {blend:[Blend::Alpha,Blend::Ps(PsOp::Normal),Blend::Over][group],
            alpha:0.57+group as f32*0.08});
    }
    out
}

fn record_original_group_stream(r:&mut Renderer,enc:&mut CommandEncoder,stage:&RenderTarget,
    pair:&[RenderTarget;2],scratch:&RenderTarget,draws:Vec<group_batch::Draw>) {
    let mut run=Vec::new();let mut pending:[Vec<Quad>;2]=[Vec::new(),Vec::new()];let mut clear=Some([0.,0.,0.,1.]);
    for draw in draws {
        match draw {
            group_batch::Draw::Stage(q)=>run.push(q),
            group_batch::Draw::Pixel {quad,clear:c}=>{assert!(c);pending[0].push(quad);}
            group_batch::Draw::Mask {quad,clear:c}=>{assert!(c);pending[1].push(quad);}
            group_batch::Draw::Composite {blend,alpha}=>{
                for k in 0..2 {r.try_draw(enc,&pair[k],Some([0.;4]),&std::mem::take(&mut pending[k])).unwrap();}
                r.try_draw(enc,stage,clear.take(),&std::mem::take(&mut run)).unwrap();
                r.try_group_composite_via_scratch(enc,stage,&pair[0],&pair[1],scratch,blend,alpha).unwrap();
            }
        }
    }
    r.try_draw(enc,stage,clear,&run).unwrap();
}

#[test]
fn retained_group_batch_preserves_every_rgba8_node_and_dynamic_pair_while_reducing_stage_passes() {
    let _options=OptimizationScope::set(knife_perf::optimizations::GROUP_FUSED|knife_perf::optimizations::PS_FETCH);
    let (mut r,control)=setup();
    control.borrow_mut().shader_capabilities=(1<<15)|(1<<19)|(1<<23);
    let stage=r.create_scene_target(CANVAS_W,CANVAS_H,"retained stage");
    let scratch=r.create_scene_target(CANVAS_W,CANVAS_H,"retained scratch");
    let old_pair=["old pixel","old mask"].map(|s|r.create_scene_target(CANVAS_W,CANVAS_H,s));
    let mut pair=["group pixel","group mask"].map(|s|r.create_scene_target(CANVAS_W,CANVAS_H,s));
    let mut cache=group_cache::Cache::default();
    let mut old_state=HashMap::new();let mut new_state=HashMap::new();
    let mut prior=None;
    for phase in [0.,1.,2.] {
        cache.begin_frame();
        let mut old=r.encoder();
        let original=group_batch_frame(&r,phase);
        record_original_group_stream(&mut r,&mut old,&stage,&old_pair,&scratch,original);
        assert_eq!(r.vita_target_passes(&old,&stage).unwrap(),3);
        quantized_graph(&old.commands,&mut old_state);
        let mut new=r.encoder();
        let frame=group_batch_frame(&r,phase);
        if knife_perf::memory_budget::GPU_GROUP_ENTRIES < 4 {
            let headroom = r.vita_cache_headroom().unwrap();
            assert!(!group_batch::render(&mut r, &mut new, &stage, &mut pair,
                &scratch, &mut cache, [0.,0.,0.,1.], frame, false));
            assert!(new.commands.is_empty(), "budget rejection precedes all recording");
            assert_eq!(r.vita_cache_headroom().unwrap(), headroom);
            continue;
        }
        assert!(group_batch::render(&mut r,&mut new,&stage,&mut pair,&scratch,&mut cache,[0.,0.,0.,1.],frame,false));
        assert_eq!(r.vita_target_passes(&new,&stage).unwrap(),1);
        let old_draws=old.commands.iter().filter(|c|matches!(c,Command::Draw {..})).count();
        let new_draws=new.commands.iter().filter(|c|matches!(c,Command::Draw {..})).count();
        if phase==0. {assert_eq!(new_draws,old_draws,"pass batching must not add producer work");}
        assert!(new_draws<=old_draws);
        quantized_graph(&new.commands,&mut new_state);
        let id=Rc::as_ptr(&stage.tex.native)as usize;
        assert_eq!(old_state[&id],new_state[&id]);
        for k in 0..2 {assert_eq!(old_state[&(Rc::as_ptr(&old_pair[k].tex.native)as usize)],
            new_state[&(Rc::as_ptr(&pair[k].tex.native)as usize)]);}
        if let Some(prior)=prior {assert_ne!(new_state[&id],prior,"live motion must keep changing results");}
        prior=Some(new_state[&id].clone());
        assert!(cache.bytes()<=knife_perf::memory_budget::GPU_GROUP_BYTES);
    }
}

#[test]
fn retained_group_batch_rejects_alias_inheritance_tail_and_admission_before_producer_recording() {
    let _options=OptimizationScope::set(knife_perf::optimizations::GROUP_FUSED|knife_perf::optimizations::PS_FETCH);
    let (mut r,control)=setup();control.borrow_mut().shader_capabilities=(1<<15)|(1<<19)|(1<<23);
    let stage=r.create_scene_target(CANVAS_W,CANVAS_H,"batch rejected stage");
    let scratch=r.create_scene_target(CANVAS_W,CANVAS_H,"batch rejected scratch");
    let mut pair=["group pixel","group mask"].map(|s|r.create_scene_target(CANVAS_W,CANVAS_H,s));
    for kind in 0..6 {
        let mut cache=group_cache::Cache::default();let mut frame=group_batch_frame(&r,0.);
        match kind {
            0=>{if let group_batch::Draw::Pixel {clear,..}=&mut frame[1] {*clear=false;}},
            1=>{if let group_batch::Draw::Pixel {quad,..}=&mut frame[1] {quad.tex=stage.tex.clone();}},
            2=>{if let group_batch::Draw::Mask {quad,..}=&mut frame[2] {
                quad.rule=Some(RuleMask::new(pair[0].tex.clone(),0.));}},
            3=>frame.push(group_batch::Draw::Pixel {quad:Quad::rect(r.white.clone(),[0.,0.,2.,2.],[1.;4]),clear:false}),
            4=>control.borrow_mut().shader_capabilities=0,
            _=>{let available=r.vita_cache_headroom().unwrap();control.borrow_mut().external_cdram_bytes=available-1024*1024;},
        }
        let mut enc=r.encoder();
        assert!(!group_batch::render(&mut r,&mut enc,&stage,&mut pair,&scratch,&mut cache,[0.,0.,0.,1.],frame,false));
        assert!(enc.commands.is_empty(),"rejected optional path records no half-produced frame");
        control.borrow_mut().shader_capabilities=(1<<15)|(1<<19)|(1<<23);
        control.borrow_mut().external_cdram_bytes=0;
    }
}

#[test]
fn retained_group_batch_reports_the_specific_rejection_reason() {
    let _options=OptimizationScope::set(knife_perf::optimizations::GROUP_FUSED|knife_perf::optimizations::PS_FETCH);
    knife_perf::set_enabled(true);
    let (mut r,control)=setup();control.borrow_mut().shader_capabilities=(1<<15)|(1<<19)|(1<<23);
    let stage=r.create_scene_target(CANVAS_W,CANVAS_H,"reason stage");
    let scratch=r.create_scene_target(CANVAS_W,CANVAS_H,"reason scratch");
    let mut pair=["reason pixel","reason mask"].map(|s|r.create_scene_target(CANVAS_W,CANVAS_H,s));
    let mut frame=group_batch_frame(&r,0.);
    if let group_batch::Draw::Pixel {clear,..}=&mut frame[1] {*clear=false;}
    let before=knife_perf::get(knife_perf::Metric::GroupBatchRejectStructure);
    let mut enc=r.encoder();
    assert!(!group_batch::render(&mut r,&mut enc,&stage,&mut pair,&scratch,
        &mut group_cache::Cache::default(),[0.,0.,0.,1.],frame,false));
    let delta=knife_perf::get(knife_perf::Metric::GroupBatchRejectStructure).delta(before);
    assert_eq!(delta.calls,1);
    knife_perf::set_enabled(false);
}

#[test]
fn plain_ps_source_rejects_every_effect_that_the_entry_omits() {
    let (r, _) = setup();
    let original = Quad::rect(r.white.clone(), [0., 0., 2., 2.], [0.3, 0.6, 0.9, 0.5]);
    assert!(plain_ps_source(&original));
    for shade in [Shade::Fill, Shade::NoAlpha, Shade::ForceAlpha, Shade::Mono,
        Shade::Nega, Shade::Text, Shade::RimText] {
        let mut q = original.clone(); q.shade = shade;
        assert!(!plain_ps_source(&q), "{shade:?}");
    }
    for row in 0..2 { for column in 0..4 {
        let mut q = original.clone(); q.haze[row][column] = 0.1;
        assert!(!plain_ps_source(&q), "haze/premultiply {row}/{column}");
    } }
    let mut q = original.clone(); q.masked = true;
    assert!(!plain_ps_source(&q));
    q = original.clone(); q.rule = Some(RuleMask::new(r.white.clone(), 0.0));
    assert!(!plain_ps_source(&q));
    q = original.clone(); q.soft = Some(SoftClip { inner: [0., 0., 1., 1.],
        pivot: [0., 0.], rot: 0., radius: 1., row: 0, texels: 4, fill: 0. });
    assert!(!plain_ps_source(&q));
    // Geometric scissor/UV/tint stay valid: those inputs are still consumed.
    q = original; q.clip = Some([[0.,0.],[1.,0.],[1.,1.],[0.,1.]]);
    q.uv = [[0.2,0.1],[0.8,0.1],[0.8,0.9],[0.2,0.9]];
    assert!(plain_ps_source(&q));
}

#[test]
fn scene_plan_contains_all_unique_draw_inputs_and_copy_source() {
    let (r, control) = setup();
    let dst = r.create_target(2, 2, "planned target");
    let src = r.create_target(2, 2, "planned source");
    let aux = r.create_target(2, 2, "planned aux");
    let mut encoder = r.encoder();
    encoder.commands.push(Command::Begin { target: dst.tex.native.clone(), clear: None, producer_clip: None });
    encoder.commands.push(Command::Draw { work: executed_work::DrawWork::pending(), vertices: vec![Vertex { pos: [0.0; 2], uv: [0.0; 2], color: [1.0; 4], haze: [[0.0; 4]; 2], soft: [[0.0; 4]; 3] }; 6], shader: EffectShader::Sprite,
        blend: EffectBlend::Alpha, textures: [Some(src.tex.native.clone()), Some(aux.tex.native.clone()), Some(src.tex.native.clone()), None], params: [0.0; 8] });
    encoder.commands.push(Command::End);
    encoder.commands.push(Command::Copy { src: dst.tex.native.clone(), dst: src.tex.native.clone(), metric: Metric::CopyPs });
    let expected_dst = dst.tex.native.resident_id().unwrap().0;
    let expected_src = src.tex.native.resident_id().unwrap().0;
    let expected_aux = aux.tex.native.resident_id().unwrap().0;
    let mut admission = |operation: &mut dyn FnMut() -> Result<()>, reason| {
        if reason == FrameAdmissionReason::AllocationRetry { Ok(false) } else { operation().map(|_| true) }
    };
    execute_with_admission(&r.device, &encoder.commands, &mut admission).unwrap();
    let c = control.borrow();
    assert_eq!(c.scene_plans[c.scene_plans.len()-2], (Some(expected_dst), vec![expected_src, expected_aux], 0));
    assert_eq!(c.scene_plans.last().unwrap(), &(Some(expected_src), vec![expected_dst], 6));
}

#[test]
fn cached_baked_residency_reload_skips_encoded_loader_and_decoder() {
    let (mut r,control)=setup();let canvas=r.create_target(2,2,"canvas-test");
    r.device.deferred_budget.set(CDRAM_GRANULE);
    let pixels=[41;16];let cached_calls=Rc::new(Cell::new(0));
    let cached={let calls=cached_calls.clone();Rc::new(move||{
        calls.set(calls.get()+1);Some((2u32,2u32,crate::PixelOwner::from(pixels.to_vec()),true))
    }) as CachedImageReload};
    let first=r.try_upload_baked(2,2,&pixels,"cached-bake").unwrap();
    let image=r.adopt_image_reload_cached(first,1,"cached-bake",false,
        Rc::new(||anyhow::bail!("cached reload must not read encoded bytes")),
        Rc::new(|_|anyhow::bail!("cached reload must not decode or grade")),Some(cached)).unwrap();
    r.set_image_rebuild_us(&image,999_000).unwrap();
    assert_eq!(cached_calls.get(),0,"initial worker result is reused as uploaded");
    let other=r.defer_altered([2,2],[2,2],Arc::from([2,12]),"other",decode_deferred_test).unwrap();
    submit_deferred(&mut r,&canvas,&[other]).unwrap();assert!(image.native.id.borrow().is_none());
    control.borrow_mut().events.clear();submit_deferred(&mut r,&canvas,&[image.clone()]).unwrap();
    assert_eq!(cached_calls.get(),1);
    assert!(!control.borrow().events.iter().any(|e|matches!(e,Event::Draw{shader:EffectShader::Alter,..})));
    assert_eq!(r.device.call(|g|g.read_texture(&image.native.resident_id().unwrap())).unwrap(),pixels);
    assert!(image.native.rebuild_us.get()<999_000,"real cheap reload replaces original bake estimate");
}

#[test]
fn indexed_gxt_registration_is_io_free_and_first_use_checks_full_source() {
    let (mut r,_) = setup();let canvas=r.create_target(2,2,"indexed-canvas");
    let bytes=gxt_fixture([4,4],0x8500_0000);let calls=Rc::new(Cell::new(0));
    let load={let calls=calls.clone();let bytes=bytes.clone();Rc::new(move||{
        calls.set(calls.get()+1);Ok(crate::ByteView::owned(bytes.clone()))
    })};
    let metadata=IndexedGxtMetadata{layout:0xa000_0000,format:0x8500_0000,payload_bytes:8};
    let image=r.defer_gxt_indexed([8,8],[4,4],bytes.len(),metadata,"indexed",load,extract_test_gxt).unwrap();
    assert_eq!(calls.get(),0,"metadata registration must not inflate/read payload");
    submit_deferred(&mut r,&canvas,&[image.clone()]).unwrap();
    submit_deferred(&mut r,&canvas,&[image]).unwrap();assert_eq!(calls.get(),1);
    assert!(GxtDescriptor::from_indexed([4,4],IndexedGxtMetadata{payload_bytes:16,..metadata}).is_err());
    let load=Rc::new(move||Ok(crate::ByteView::owned(bytes.clone())));
    // DXT1/DXT5 both have 16-byte aligned storage here. A plausible indexed
    // envelope must still fail the full loaded descriptor comparison.
    let changed=r.defer_gxt_indexed([8,8],[4,4],80,
        IndexedGxtMetadata{format:0x8700_0000,payload_bytes:16,..metadata},"changed",load,extract_test_gxt).unwrap();
    assert!(submit_deferred(&mut r,&canvas,&[changed]).is_err());
}

// Actual facade routes use the process-wide feature selection. Run this suite
// with --test-threads=1; restore even when an assertion unwinds.
struct OptimizationScope(u64);
impl OptimizationScope {
    fn set(mask: u64) -> Self {
        let previous = knife_perf::optimizations::mask();
        knife_perf::optimizations::set(mask);
        Self(previous)
    }
}
impl Drop for OptimizationScope {
    fn drop(&mut self) { knife_perf::optimizations::set(self.0); }
}

#[test]
fn plain_sprite22_actual_route_requires_capability_and_complete_plain_inputs() {
    let (mut r, control) = setup();
    let target = r.create_target(4, 4, "plain-route");
    let source = r.upload(2, 2, Upload::Rgba8(&[127; 16]), "source");
    for kind in 0..8 {
        let mut q = Quad::rect(source.clone(), [0.0, 0.0, 2.0, 2.0], [0.7; 4]);
        match kind {
            1 => q.shade = Shade::Nega,
            2 => q.haze[0][0] = 0.2,
            3 => q.haze[0][3] = 1.0,
            4 => q.soft = Some(SoftClip { inner: [0., 0., 2., 2.], pivot: [0., 0.],
                rot: 0., radius: 1., row: 0, texels: 4, fill: 0. }),
            5 => q.rule = Some(RuleMask::new(r.white.clone(), 0.5)),
            6 => q.masked = true,
            7 => { q.clip = Some(q.pos); q.haze[0][3] = -0.0; },
            _ => {},
        }
        control.borrow_mut().shader_capabilities = 1 << 22;
        control.borrow_mut().events.clear();
        let mut enc = r.encoder();
        r.try_draw(&mut enc, &target, Some([0.; 4]), &[q]).unwrap();
        r.try_present(enc, &target).unwrap();
        let trace = control.borrow();
        let shader = trace.events.iter().find_map(|e| match e {
            Event::Draw { shader, .. } => Some(*shader), _ => None,
        }).unwrap();
        assert_eq!(shader == EffectShader::PlainSprite, kind == 0 || kind == 7, "case {kind}");
    }
    control.borrow_mut().shader_capabilities = 0;
    control.borrow_mut().events.clear();
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &target, None,
        &[Quad::rect(source, [0., 0., 2., 2.], [1.; 4])]).unwrap();
    r.try_present(enc, &target).unwrap();
    assert!(control.borrow().events.iter().any(|e| matches!(e,
        Event::Draw { shader: EffectShader::Sprite, .. })));
}

#[test]
fn plain_ps19_23_actual_route_preserves_complex_and_capability_fallbacks() {
    let _options = OptimizationScope::set(knife_perf::optimizations::PS_FETCH);
    let (mut r, control) = setup();
    let target = r.create_target(4, 4, "plain-ps-route");
    for kind in 0..9 {
        let mut q = Quad { blend: Blend::Ps(PsOp::Normal),
            ..Quad::rect(r.white.clone(), [0., 0., 2., 2.], [0.7; 4]) };
        match kind {
            1 => q.shade = Shade::Fill,
            2 => q.haze[0][0] = 0.2,
            3 => q.haze[0][3] = 1.0,
            4 => q.soft = Some(SoftClip { inner: [0., 0., 2., 2.], pivot: [0., 0.],
                rot: 0., radius: 1., row: 0, texels: 4, fill: 0. }),
            5 => q.rule = Some(RuleMask::new(r.white.clone(), 0.5)),
            6 => q.masked = true,
            7 => q.blend = Blend::Ps(PsOp::Add),
            8 => q.shade = Shade::NoAlpha,
            _ => {},
        }
        control.borrow_mut().shader_capabilities = 1 << 23;
        control.borrow_mut().events.clear();
        let mut enc = r.encoder();
        r.try_draw(&mut enc, &target, None, &[q]).unwrap();
        r.try_present(enc, &target).unwrap();
        let trace = control.borrow();
        let draw = trace.events.iter().find_map(|e| match e {
            Event::Draw { shader, blend, params, .. } => Some((*shader, *blend, *params)), _ => None,
        }).unwrap();
        if matches!(kind, 0 | 1 | 8) {
            assert_eq!(draw.0, EffectShader::PsPlain19);
            assert_eq!(draw.1, EffectBlend::Opaque);
            assert_eq!(draw.2, [19., u32::from(kind == 1) as f32, 4., 4., -1., 0., u32::from(kind == 8) as f32, 0.]);
            assert!(!trace.events.iter().any(|e| matches!(e, Event::Copy { .. })));
        } else {
            assert_eq!(draw.0, EffectShader::Ps, "case {kind}");
            assert!(trace.events.iter().any(|e| matches!(e, Event::Copy { .. })));
        }
    }
    control.borrow_mut().shader_capabilities = 0;
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &target, None, &[Quad { blend: Blend::Ps(PsOp::Normal),
        ..Quad::rect(r.white.clone(), [0., 0., 2., 2.], [1.; 4]) }]).unwrap();
    assert!(enc.commands.iter().any(|e| matches!(e, Command::Copy { .. })));
    assert!(enc.commands.iter().any(|e| matches!(e,
        Command::Draw { shader: EffectShader::Ps, .. })));
}

#[test]
fn fused_groups_append_to_one_stage_begin_and_keep_newly_opened_pass_owned() {
    let _options = OptimizationScope::set(knife_perf::optimizations::GROUP_FUSED);
    for with_initial_clear in [false, true] {
        let (mut r, control) = setup();
        let stage = r.create_target(4, 4, "stage");
        let pixel = r.create_target(4, 4, "pixel");
        let mask = r.create_target(4, 4, "mask");
        let scratch = r.create_target(4, 4, "scratch");
        let stage_id = stage.tex.native.resident_id().unwrap().0;
        control.borrow_mut().shader_capabilities = 1 << 15;
        control.borrow_mut().events.clear();
        let mut enc = r.encoder();
        if with_initial_clear { r.try_draw(&mut enc, &stage, Some([0.; 4]), &[]).unwrap(); }
        for alpha in [0.3, 0.7] {
            r.try_group_composite_via_scratch(&mut enc, &stage, &pixel, &mask,
                &scratch, Blend::Alpha, alpha).unwrap();
        }
        assert_eq!(enc.commands.iter().filter(|c| matches!(c, Command::Begin { .. })).count(), 1);
        assert!(!enc.commands.iter().any(|c| matches!(c, Command::End | Command::Copy { .. })));
        assert!(enc.open.as_ref().is_some_and(|t| Rc::ptr_eq(t, &stage.tex.native)));
        r.try_present(enc, &stage).unwrap();
        {
            let trace = control.borrow();
            assert_eq!(trace.events.iter().filter(|e| matches!(e, Event::Begin { id, .. } if *id == stage_id)).count(), 1);
            assert_eq!(trace.events.iter().filter(|e| matches!(e, Event::End)).count(), 1);
            let groups: Vec<_> = trace.events.iter().filter_map(|e| match e {
                Event::Draw { shader: EffectShader::GroupComposite, vertices, .. } => Some(vertices),
                _ => None,
            }).collect();
            assert_eq!(groups.len(), 1, "compatible groups batch without losing their geometry");
            assert_eq!(groups[0].len(), 12);
            assert!(groups[0][..6].iter().all(|v| v.color[3].to_bits() == 0.3f32.to_bits()));
            assert!(groups[0][6..].iter().all(|v| v.color[3].to_bits() == 0.7f32.to_bits()));
        }
        // A subsequent producer must close the newly opened stage pass, then
        // a later composite must reopen it without a nested Begin.
        let mut enc = r.encoder();
        r.try_group_composite(&mut enc, &stage, &pixel, &mask, Blend::Alpha, 0.3).unwrap();
        r.try_draw(&mut enc, &pixel, None,
            &[Quad::rect(r.white.clone(), [0., 0., 2., 2.], [1.; 4])]).unwrap();
        r.try_group_composite(&mut enc, &stage, &pixel, &mask, Blend::Alpha, 0.7).unwrap();
        r.try_present(enc, &stage).unwrap();
        assert!(control.borrow().active.is_none());
    }
}

#[test]
fn plain_forcealpha_route_preserves_blend_and_rejects_omitted_inputs() {
    let _options = OptimizationScope::set(knife_perf::optimizations::PLAIN_FORCEALPHA);
    let (mut r, control) = setup();
    let target = r.create_target(4, 4, "glow-route");
    for kind in 0..9 {
        let mut q = Quad::rect(r.white.clone(), [0., 0., 2., 2.], [0.3, 0.6, 0.9, 0.25]);
        q.shade = Shade::ForceAlpha; q.blend = Blend::Add;
        match kind {
            1 => q.haze[1][0] = 0.1,
            2 => q.haze[0][3] = 1.0,
            3 => q.soft = Some(SoftClip { inner: [0., 0., 2., 2.], pivot: [0., 0.],
                rot: 0., radius: 1., row: 0, texels: 4, fill: 0. }),
            4 => q.rule = Some(RuleMask::new(r.white.clone(), 0.5)),
            5 => q.masked = true,
            6 => { q.clip = Some(q.pos); q.haze[0][3] = -0.0; },
            _ => {},
        }
        control.borrow_mut().shader_capabilities = if kind == 7 { 0 } else { 1 << 26 };
        knife_perf::optimizations::set(if kind == 8 { 0 } else { knife_perf::optimizations::PLAIN_FORCEALPHA });
        control.borrow_mut().events.clear();
        let mut enc = r.encoder();
        r.try_draw(&mut enc, &target, Some([0.; 4]), &[q]).unwrap();
        r.try_present(enc, &target).unwrap();
        let trace = control.borrow();
        let (shader, blend, vertices) = trace.events.iter().find_map(|e| match e {
            Event::Draw { shader, blend, vertices, .. } => Some((*shader, *blend, vertices)), _ => None,
        }).unwrap();
        assert_eq!(shader == EffectShader::PlainForceAlpha, kind == 0 || kind == 6, "case {kind}");
        if kind == 0 || kind == 6 {
            assert_eq!(blend, EffectBlend::Add);
            assert!(vertices.iter().all(|v| v.color == [0.3, 0.6, 0.9, 0.25]));
        }
    }
}

#[test]
fn cropped_forcealpha_keeps_full_target_sampling_and_destination_blend() {
    let _options = OptimizationScope::set(knife_perf::optimizations::PLAIN_FORCEALPHA);
    let (mut r, control) = setup();
    control.borrow_mut().shader_capabilities = 1 << 26;
    let canvas = r.create_scene_target(1920, 1080, "archive canvas");
    let glow = r.create_scene_target(1920, 1080, "archive glow");
    let mut q = Quad::rect(glow.tex.clone(), [0., 0., 1920., 1080.], [1., 1., 1., 0.25]);
    q.shade = Shade::ForceAlpha; q.blend = Blend::Add;
    q.clip = Some([[200., 100.], [600., 100.], [600., 400.], [200., 400.]]);
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &canvas, Some([0.; 4]), &[q]).unwrap();
    r.try_present(enc, &canvas).unwrap();
    let trace = control.borrow();
    let vertices = trace.events.iter().find_map(|e| match e {
        Event::Draw { shader: EffectShader::PlainForceAlpha, blend: EffectBlend::Add, vertices, .. } => Some(vertices),
        _ => None,
    }).unwrap();
    assert!(!vertices.is_empty());
    for v in vertices {
        // Original full-screen UV and clip-space transform still agree. The
        // small geometry must not stretch the whole mask into the book region.
        assert!((v.pos[0] - (v.uv[0] * 2. - 1.)).abs() < 0.00001);
        assert!((v.pos[1] - (1. - v.uv[1] * 2.)).abs() < 0.00001);
        assert!(v.uv[0] >= 200./1920. - 0.00001 && v.uv[0] <= 600./1920. + 0.00001);
        assert!(v.uv[1] >= 100./1080. - 0.00001 && v.uv[1] <= 400./1080. + 0.00001);
        assert_eq!(v.color[3], 0.25);
    }
}

#[test]
fn blend_chain_retains_both_sources_and_the_original_ps_order() {
    let _options = OptimizationScope::set(knife_perf::optimizations::PS_FETCH | knife_perf::optimizations::BLEND_CHAIN);
    let (mut r, control) = setup();
    control.borrow_mut().shader_capabilities = (1 << 25) | (1 << 18) | (1 << 27);
    let target = r.create_scene_target(1920, 1080, "chain target");
    let source = r.create_target(8, 8, "second source");
    let mut a = Quad::rect(r.white.clone(), [0., 0., 1920., 1080.], [0.2, 0.4, 0.6, 0.5]);
    let mut b = Quad::rect(source.tex.clone(), [0., 0., 1920., 1080.], [0.8, 0.7, 0.6, 0.3]);
    a.blend = Blend::Ps(PsOp::Darken); b.blend = Blend::Ps(PsOp::Normal);
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &target, None, &[a, b]).unwrap();
    assert!(!enc.commands.iter().any(|c| matches!(c, Command::Copy { .. })));
    let draws: Vec<_> = enc.commands.iter().filter_map(|c| match c {
        Command::Draw { shader, textures, params, vertices, .. } => Some((shader, textures, params, vertices)), _ => None,
    }).collect();
    assert_eq!(draws.len(), 1);
    let (shader, textures, params, vertices) = draws[0];
    assert_eq!(*shader, EffectShader::PsChain2);
    assert_eq!(&params[..2], &[2., 19.]);
    assert!(Rc::ptr_eq(textures[0].as_ref().unwrap(), &r.white.native));
    assert!(Rc::ptr_eq(textures[2].as_ref().unwrap(), &source.tex.native));
    assert!(vertices.iter().all(|v| v.color == [0.2, 0.4, 0.6, 0.5] && v.haze[1] == [0.8, 0.7, 0.6, 0.3]));
}

#[test]
fn blend_chain_partitions_overlap_without_stretching_or_double_drawing() {
    let _options = OptimizationScope::set(knife_perf::optimizations::PS_FETCH | knife_perf::optimizations::BLEND_CHAIN);
    let (mut r, control) = setup();
    control.borrow_mut().shader_capabilities = (1 << 25) | (1 << 18) | (1 << 27);
    let target = r.create_scene_target(1920, 1080, "partial chain");
    let mut a = Quad::rect(r.white.clone(), [0., 0., 1440., 1080.], [1.; 4]);
    let mut b = Quad::rect(r.white.clone(), [480., 0., 1440., 1080.], [1.; 4]);
    a.blend = Blend::Ps(PsOp::Darken); b.blend = Blend::Ps(PsOp::Normal);
    let mut enc = r.encoder();
    r.try_draw(&mut enc, &target, None, &[a, b]).unwrap();
    let mut area = 0.0f32;
    let mut chains = 0;
    for command in &enc.commands {
        let Command::Draw { shader, vertices, .. } = command else { continue };
        chains += usize::from(*shader == EffectShader::PsChain2);
        for triangle in vertices.chunks_exact(3) {
            let p = [0, 1, 2].map(|i| [(triangle[i].pos[0] + 1.) * 960., (1. - triangle[i].pos[1]) * 540.]);
            area += ((p[1][0]-p[0][0])*(p[2][1]-p[0][1]) - (p[1][1]-p[0][1])*(p[2][0]-p[0][0])).abs() * 0.5;
        }
        if *shader == EffectShader::PsChain2 {
            for v in vertices {
                let x = (v.pos[0] + 1.) * 960.;
                assert!((v.uv[0] - x / 1440.).abs() < 0.00001);
                assert!((v.haze[0][0] - (x - 480.) / 1440.).abs() < 0.00001);
            }
        }
    }
    assert_eq!(chains, 1);
    assert!((area - 1920. * 1080.).abs() < 1., "partition must cover the union exactly once");
}

#[test]
fn blend_chain_falls_back_for_small_warped_or_unavailable_inputs() {
    let _options = OptimizationScope::set(knife_perf::optimizations::PS_FETCH | knife_perf::optimizations::BLEND_CHAIN);
    let (mut r, control) = setup();
    let target = r.create_scene_target(1920, 1080, "chain fallbacks");
    for case in 0..4 {
        control.borrow_mut().shader_capabilities = (1 << 25) | (1 << 18) | if case == 3 { 0 } else { 1 << 27 };
        let rect = if case == 0 { [0., 0., 40., 40.] } else { [0., 0., 1920., 1080.] };
        let mut a = Quad::rect(r.white.clone(), rect, [1.; 4]);
        let mut b = a.clone();
        a.blend = Blend::Ps(PsOp::Darken); b.blend = Blend::Ps(PsOp::Normal);
        if case == 1 { b.uv[2][0] = 0.75; }
        if case == 2 { b.shade = Shade::NoAlpha; }
        let mut enc = r.encoder();
        r.try_draw(&mut enc, &target, None, &[a, b]).unwrap();
        assert!(!enc.commands.iter().any(|c| matches!(c, Command::Draw { shader: EffectShader::PsChain2, .. })), "case {case}");
        assert_eq!(enc.commands.iter().filter(|c| matches!(c, Command::Draw { .. })).count(), 2, "case {case}");
    }
}
#[test]
fn exact_palette_keeps_transparent_rgba_and_reload_budget() {
    for pooled in [false,true] {
        let _options = OptimizationScope::set(if pooled { knife_perf::optimizations::TEXTURE_POOL } else { 0 });
        let (mut r, control) = setup();
        let mut px=Vec::new();
        for _ in 0..400 { for a in 0..=255 { px.extend_from_slice(&[19,37,91,a]); } }
        let tex=r.try_upload_baked(256,400,&px,"exact alpha palette").unwrap();
        assert_eq!(tex.native.bpp,1);
        assert_eq!(tex.native.allocation_bytes().unwrap(),Gxm::texture_charge(103424).unwrap() as usize);
        let read=r.device.call(|g|g.read_texture(tex.native.id.borrow().as_ref().unwrap())).unwrap();
        assert_eq!(read,px);
        let expected=px.clone();
        let tex=r.adopt_image_reload_owned(tex,1,"palette reload",false,Rc::new(||Ok(vec![1])),
            Rc::new(move |_|Ok((256,400,expected.clone().into(),false)))).unwrap();
        let id=tex.native.id.borrow_mut().take().unwrap();r.device.retire(&id);
        tex.native.release_resident_charge().unwrap();
        let mut enc=r.encoder(); let target=r.create_target(8,8,"palette consumer");
        r.try_draw(&mut enc,&target,None,&[Quad::rect(tex.clone(),[0.,0.,8.,8.],[1.;4])]).unwrap();
        r.try_present(enc,&target).unwrap();
        let read=r.device.call(|g|g.read_texture(tex.native.id.borrow().as_ref().unwrap())).unwrap();
        assert_eq!(read,px);
        assert!(control.borrow().events.iter().any(|e|matches!(e,Event::Create{format:TextureFormat::Indexed8FromRgba,..})));
    }
}

#[test]
fn palette_admission_uses_indices_and_palette_before_eviction() {
    let _options=OptimizationScope::set(0);
    let (r,control)=setup();
    let available=r.device.call(|g|g.available_cdram()).unwrap();
    control.borrow_mut().external_cdram_bytes=available-256*1024;
    let pixels=[19,37,91,127].repeat(256*400);
    assert!(r.try_reserve_image_upload(256,400,4,false).is_err());
    r.try_reserve_baked_image_upload(256,400,&pixels).unwrap();
    let tex=r.try_upload_baked(256,400,&pixels,"small palette allowance").unwrap();
    assert!(tex.native.indexed);
    assert_eq!(tex.native.allocation_bytes().unwrap(),256*1024);
    let error=r.try_reserve_baked_image_upload(256,400,&pixels[..7]).unwrap_err();
    assert!(!Renderer::is_image_memory_pressure(&error));
}
#[test]
fn stable_pack_eighty_old_new_layers_fit_with_required_targets_and_ui() {
    for pooled in [0,knife_perf::optimizations::TEXTURE_POOL] {
        let _options=OptimizationScope::set(pooled);
        let (mut r,control)=setup();
        control.borrow_mut().cdram_limit=Some(48*1024*1024);
        let canvas=r.create_scene_target(1920,1080,"stable main");
        let _composite=r.create_scene_target(1920,1080,"stable composite");
        let ui=r.try_upload(960,540,Upload::Rgba8(&vec![128;960*540*4]),"visible UI").unwrap();
        let pixels:Vec<_>=(0..512*256).flat_map(|i|[i as u8,(i>>8) as u8,91,127]).collect();
        let mut versions=Vec::new();
        for _ in 0..80 {
            r.try_reserve_baked_image_upload(512,256,&pixels).unwrap();
            let tex=r.try_upload_baked(512,256,&pixels,"stable old/new").unwrap();
            assert_eq!(tex.native.allocation_bytes().unwrap(),512*1024);
            versions.push(tex);
        }
        let mut quads:Vec<_>=versions.iter().map(|tex|Quad::rect(tex.clone(),[0.,0.,1920.,1080.],[1.;4])).collect();
        quads.push(Quad::rect(ui,[0.,0.,1920.,1080.],[1.;4]));
        let mut enc=r.encoder();r.try_draw(&mut enc,&canvas,Some([0.;4]),&quads).unwrap();
        r.try_present(enc,&canvas).unwrap();
        assert!(versions.iter().all(|tex|tex.native.resident_id().is_ok()));
        assert!(r.device.call(|g|g.available_cdram()).unwrap()>0);
    }
}
