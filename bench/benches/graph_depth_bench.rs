//! Layered imports with many paths to the same modules. Measure both the
//! default revalidation path and traversal on an explicitly reusable snapshot.

use criterion::{Criterion, criterion_group, criterion_main};
use hearth_bench::bench_engine;
use hearth_proto::{GraphOp, GraphOutput, GraphParams};
use hearth_tools::graph;
use std::fmt::Write;
use std::hint::black_box;
use std::path::Path;

const WIDTH: usize = 24;
const DEPTH: usize = 4;

fn layered_imports(root: &Path) {
    for layer in 0..=DEPTH {
        let mut source = String::new();
        if layer < DEPTH {
            for target in 0..WIDTH {
                writeln!(source, "import './layer{}_{target}';", layer + 1).unwrap();
            }
        }
        source.push_str("export const value = true;\n");
        for index in 0..WIDTH {
            std::fs::write(root.join(format!("layer{layer}_{index}.ts")), &source).unwrap();
        }
    }
}

fn bench_graph_depth(c: &mut Criterion) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    layered_imports(&root);
    let engine = bench_engine(&root);
    let mut group = c.benchmark_group("graph_depth");
    for depth in [1, DEPTH as u32] {
        let path = "layer0_0.ts".to_owned();
        for (name, op) in [
            (
                "deps",
                GraphOp::Deps {
                    path: path.clone(),
                    depth,
                },
            ),
            (
                "rdeps",
                GraphOp::Rdeps {
                    path: format!("layer{DEPTH}_0.ts"),
                    depth,
                    verify: false,
                },
            ),
            ("neighborhood", GraphOp::Neighborhood { path, depth }),
        ] {
            let mut params = GraphParams::new(root.display().to_string(), op);
            let result = graph(&engine, &params).unwrap();
            let count = match result.output {
                GraphOutput::Deps(r) => r.edges.len(),
                GraphOutput::Rdeps(r) => r.importers.len(),
                GraphOutput::Neighborhood(r) => r.edges.len(),
                _ => unreachable!(),
            };
            let expected = if depth == 1 {
                WIDTH
            } else if name == "neighborhood" {
                DEPTH * WIDTH * WIDTH
            } else {
                WIDTH + (DEPTH - 1) * WIDTH * WIDTH
            };
            assert_eq!(count, expected);
            for (mode, stale) in [("sweep", None), ("snapshot", Some(u64::MAX))] {
                params.max_stale_ms = stale;
                group.bench_function(format!("{name}/{depth}/{mode}"), |b| {
                    b.iter(|| black_box(graph(&engine, &params).unwrap()));
                });
            }
        }
    }
    group.finish();
}

criterion_group!(benches, bench_graph_depth);
criterion_main!(benches);
