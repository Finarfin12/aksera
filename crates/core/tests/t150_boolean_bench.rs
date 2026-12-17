use font_editor_core::boolean::{
    check_winding_ok, contour_signed_area, reverse_contour, total_area_abs, BoolOp, BooleanError,
};
use font_editor_core::{ellipse, rectangle, Contour, Node, Point};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Instant;

struct Case {
    name: &'static str,
    a: Vec<Contour>,
    b: Vec<Contour>,
    expected_union: Option<f64>,
    expected_diff: Option<f64>,
    expected_inter: Option<f64>,
}

fn figure_eight(cx: f64, cy: f64, r: f64) -> Contour {
    let nodes = vec![
        Node::corner(Point::new(cx, cy)),
        Node::corner(Point::new(cx - r, cy + r)),
        Node::corner(Point::new(cx + r, cy + r)),
        Node::corner(Point::new(cx, cy)),
        Node::corner(Point::new(cx - r, cy - r)),
        Node::corner(Point::new(cx + r, cy - r)),
    ];
    Contour {
        nodes,
        closed: true,
    }
}

fn nested_three_levels() -> Vec<Contour> {
    let outer = rectangle(Point::new(0.0, 0.0), Point::new(800.0, 800.0));
    let mut hole1 = rectangle(Point::new(100.0, 100.0), Point::new(700.0, 700.0));
    reverse_contour(&mut hole1);
    let island = rectangle(Point::new(200.0, 200.0), Point::new(600.0, 600.0));
    let mut hole2 = rectangle(Point::new(300.0, 300.0), Point::new(500.0, 500.0));
    reverse_contour(&mut hole2);
    vec![outer, hole1, island, hole2]
}

fn circle_1000_nodes(cx: f64, cy: f64, r: f64) -> Contour {
    let n = 1000;
    let nodes = (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * (i as f64) / (n as f64);
            Node::corner(Point::new(cx + r * a.cos(), cy + r * a.sin()))
        })
        .collect();
    Contour {
        nodes,
        closed: true,
    }
}

fn build_zero_segment_rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Contour {
    let nodes = vec![
        Node::corner(Point::new(x0, y0)),
        Node::corner(Point::new(x0, y0)), // zero-length
        Node::corner(Point::new(x1, y0)),
        Node::corner(Point::new(x1, y1)),
        Node::corner(Point::new(x1, y1)), // zero-length
        Node::corner(Point::new(x0, y1)),
    ];
    Contour {
        nodes,
        closed: true,
    }
}

fn nearly_parallel_curves() -> (Vec<Contour>, Vec<Contour>) {
    let mut a = rectangle(Point::new(0.0, 0.0), Point::new(400.0, 200.0));
    a.nodes[2].incoming = Some(Point::new(266.0, 210.0));
    a.nodes[3].outgoing = Some(Point::new(133.0, 210.0));
    let mut b = rectangle(Point::new(0.0, 100.0), Point::new(400.0, 300.0));
    b.nodes[0].outgoing = Some(Point::new(133.0, 110.5));
    b.nodes[1].incoming = Some(Point::new(266.0, 110.5));
    (vec![a], vec![b])
}

fn glyph_outline_cases() -> Vec<(&'static str, Vec<Contour>, Vec<Contour>)> {
    let r = |x0, y0, x1, y1| rectangle(Point::new(x0, y0), Point::new(x1, y1));
    let e = |x0, y0, x1, y1| ellipse(Point::new(x0, y0), Point::new(x1, y1));
    let hole = |mut c: Contour| {
        reverse_contour(&mut c);
        c
    };
    let bar = r(0.0, 300.0, 600.0, 420.0);
    vec![
        ("glyph_A", vec![r(50.0, 0.0, 150.0, 700.0), r(350.0, 0.0, 450.0, 700.0), r(50.0, 250.0, 450.0, 350.0)], vec![bar.clone()]),
        ("glyph_B", vec![r(50.0, 0.0, 150.0, 700.0), e(100.0, 350.0, 500.0, 700.0), e(100.0, 0.0, 520.0, 400.0)], vec![bar.clone()]),
        ("glyph_C", vec![e(40.0, 0.0, 520.0, 700.0), hole(e(140.0, 90.0, 420.0, 610.0))], vec![r(300.0, 180.0, 560.0, 520.0)]),
        ("glyph_D", vec![r(50.0, 0.0, 150.0, 700.0), e(80.0, 0.0, 520.0, 700.0)], vec![hole(e(180.0, 90.0, 420.0, 610.0))]),
        ("glyph_E", vec![r(50.0, 0.0, 150.0, 700.0), r(50.0, 600.0, 450.0, 700.0), r(50.0, 300.0, 390.0, 400.0), r(50.0, 0.0, 450.0, 100.0)], vec![bar.clone()]),
        ("glyph_F", vec![r(50.0, 0.0, 150.0, 700.0), r(50.0, 600.0, 450.0, 700.0), r(50.0, 300.0, 390.0, 400.0)], vec![bar.clone()]),
        ("glyph_G", vec![e(40.0, 0.0, 520.0, 700.0), hole(e(140.0, 90.0, 420.0, 610.0)), r(320.0, 260.0, 520.0, 360.0)], vec![r(300.0, 360.0, 560.0, 540.0)]),
        ("glyph_H", vec![r(50.0, 0.0, 150.0, 700.0), r(400.0, 0.0, 500.0, 700.0), r(50.0, 300.0, 500.0, 400.0)], vec![r(200.0, 200.0, 350.0, 500.0)]),
        ("glyph_I", vec![r(200.0, 0.0, 300.0, 700.0), r(120.0, 620.0, 380.0, 700.0), r(120.0, 0.0, 380.0, 80.0)], vec![bar.clone()]),
        ("glyph_L", vec![r(50.0, 0.0, 150.0, 700.0), r(50.0, 0.0, 460.0, 100.0)], vec![r(0.0, 0.0, 200.0, 200.0)]),
        ("glyph_O", vec![e(40.0, 0.0, 540.0, 700.0), hole(e(150.0, 100.0, 430.0, 600.0))], vec![bar.clone()]),
        ("glyph_P", vec![r(50.0, 0.0, 150.0, 700.0), e(100.0, 320.0, 500.0, 700.0)], vec![hole(e(200.0, 410.0, 400.0, 610.0))]),
        ("glyph_Q", vec![e(40.0, 0.0, 540.0, 700.0), hole(e(150.0, 100.0, 430.0, 600.0)), r(340.0, -60.0, 560.0, 160.0)], vec![bar.clone()]),
        ("glyph_R", vec![r(50.0, 0.0, 150.0, 700.0), e(100.0, 320.0, 480.0, 700.0), r(240.0, 0.0, 480.0, 380.0)], vec![r(300.0, 0.0, 400.0, 250.0)]),
        ("glyph_S", vec![e(60.0, 320.0, 480.0, 700.0), e(40.0, 0.0, 500.0, 420.0)], vec![r(0.0, 280.0, 600.0, 380.0)]),
        ("glyph_T", vec![r(200.0, 0.0, 300.0, 700.0), r(40.0, 600.0, 460.0, 700.0)], vec![r(100.0, 500.0, 400.0, 650.0)]),
        ("glyph_U", vec![r(50.0, 180.0, 150.0, 700.0), r(380.0, 180.0, 480.0, 700.0), e(50.0, 0.0, 480.0, 420.0)], vec![r(150.0, 120.0, 380.0, 500.0)]),
        ("glyph_a", vec![e(50.0, 0.0, 450.0, 500.0), r(350.0, 0.0, 450.0, 500.0)], vec![hole(e(140.0, 120.0, 350.0, 360.0))]),
        ("glyph_o", vec![e(50.0, 0.0, 470.0, 500.0), hole(e(150.0, 90.0, 370.0, 410.0))], vec![r(0.0, 200.0, 500.0, 300.0)]),
        ("glyph_s", vec![e(60.0, 210.0, 420.0, 500.0), e(40.0, 0.0, 440.0, 290.0)], vec![r(100.0, 180.0, 380.0, 320.0)]),
    ]
}

fn run_one(
    name: &str,
    op_name: &str,
    f: impl FnOnce() -> Result<Vec<Contour>, BooleanError>,
    expected_area: Option<f64>,
) -> (bool, bool, f64, f64, bool, Option<String>) {
    let t0 = Instant::now();
    let res = catch_unwind(AssertUnwindSafe(f));
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    match res {
        Err(_) => (false, false, 100.0, ms, true, Some("panic".into())),
        Ok(Err(e)) => (false, false, 100.0, ms, false, Some(e.to_string())),
        Ok(Ok(out)) => {
            let all_closed = out.iter().all(|c| c.closed);
            let winding_ok = check_winding_ok(&out);
            let area = total_area_abs(&out);
            let rel_err = if let Some(exp) = expected_area {
                if exp.abs() > 1e-6 {
                    ((area - exp).abs() / exp.abs()) * 100.0
                } else {
                    area.abs()
                }
            } else {
                0.0
            };
            let _ = (name, op_name);
            (all_closed, winding_ok, rel_err, ms, false, None)
        }
    }
}

fn run_suite(
    backend_name: &str,
    op_fn: fn(&[Contour], &[Contour], BoolOp) -> Result<Vec<Contour>, BooleanError>,
) {
    let (np_a, np_b) = nearly_parallel_curves();
    let tangent_a = ellipse(Point::new(0.0, 0.0), Point::new(200.0, 200.0));
    let tangent_b = ellipse(Point::new(200.0, 0.0), Point::new(400.0, 200.0));
    let circle_area = contour_signed_area(&tangent_a).abs();
    let c1000_a = circle_1000_nodes(300.0, 300.0, 200.0);
    let c1000_b = circle_1000_nodes(420.0, 300.0, 200.0);

    let mut cases = vec![
        Case {
            name: "1_coincident_edges",
            a: vec![rectangle(Point::new(0.0, 0.0), Point::new(200.0, 200.0))],
            b: vec![rectangle(Point::new(200.0, 0.0), Point::new(400.0, 200.0))],
            expected_union: Some(80_000.0),
            expected_diff: Some(40_000.0),
            expected_inter: Some(0.0),
        },
        Case {
            name: "2_tangent_curves",
            a: vec![tangent_a],
            b: vec![tangent_b],
            expected_union: Some(circle_area * 2.0),
            expected_diff: Some(circle_area),
            expected_inter: Some(0.0),
        },
        Case {
            name: "3_figure_eight",
            a: vec![figure_eight(200.0, 200.0, 100.0)],
            b: vec![rectangle(Point::new(150.0, 150.0), Point::new(250.0, 250.0))],
            expected_union: None,
            expected_diff: None,
            expected_inter: None,
        },
        Case {
            name: "4_nested_3_levels",
            a: nested_three_levels(),
            b: vec![rectangle(Point::new(350.0, 0.0), Point::new(450.0, 800.0))],
            expected_union: Some(800.0 * 800.0 - 600.0 * 600.0 + 400.0 * 400.0 - 200.0 * 200.0 + (600.0 - 400.0) * 100.0 + (200.0) * 100.0),
            expected_diff: None,
            expected_inter: None,
        },
        Case {
            name: "5_nearly_parallel",
            a: np_a,
            b: np_b,
            expected_union: None,
            expected_diff: None,
            expected_inter: None,
        },
        Case {
            name: "6_contour_1000_nodes",
            a: vec![c1000_a],
            b: vec![c1000_b],
            expected_union: None,
            expected_diff: None,
            expected_inter: None,
        },
        Case {
            name: "7_zero_length_segments",
            a: vec![build_zero_segment_rect(0.0, 0.0, 200.0, 200.0)],
            b: vec![build_zero_segment_rect(100.0, 100.0, 300.0, 300.0)],
            expected_union: Some(70_000.0),
            expected_diff: Some(30_000.0),
            expected_inter: Some(10_000.0),
        },
    ];

    for (gname, ga, gb) in glyph_outline_cases() {
        cases.push(Case {
            name: gname,
            a: ga,
            b: gb,
            expected_union: None,
            expected_diff: None,
            expected_inter: None,
        });
    }

    println!("=== T-150 BACKEND: {backend_name} ===");
    println!("case,op,closed,winding_ok,area_err_pct,ms,panic,error");
    let mut failures = 0usize;
    let mut max_ms = 0.0_f64;
    for case in &cases {
        for (op, op_name, exp) in [
            (BoolOp::Union, "union", case.expected_union),
            (BoolOp::Difference, "diff", case.expected_diff),
            (BoolOp::Intersection, "inter", case.expected_inter),
        ] {
            let (closed, winding, err_pct, ms, panicked, err_msg) =
                run_one(case.name, op_name, || op_fn(&case.a, &case.b, op), exp);
            max_ms = max_ms.max(ms);
            let area_ok = exp.is_none() || err_pct < 0.5;
            let pass = closed && winding && area_ok && !panicked && err_msg.is_none() && ms < 50.0;
            if !pass {
                failures += 1;
            }
            println!(
                "{},{},{},{},{:.4},{:.3},{},{}",
                case.name,
                op_name,
                closed,
                winding,
                err_pct,
                ms,
                panicked,
                err_msg.unwrap_or_default()
            );
        }
    }
    println!("SUMMARY {backend_name}: cases={} ops={} failures={} max_ms={:.3}", cases.len(), cases.len() * 3, failures, max_ms);
}

#[test]
fn t150_compare_linesweeper() {
    run_suite(
        "linesweeper-0.5.0",
        font_editor_core::boolean::linesweeper_backend::boolean_op,
    );
}
