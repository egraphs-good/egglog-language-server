#[path = "../../../egglog-language-server/src/builtins.rs"]
mod builtins;

use builtins::{CORE_PRIMITIVES, CORE_SORTS, EXPERIMENTAL_PRIMITIVES, EXPERIMENTAL_SORTS};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut core = egglog::EGraph::default();
    let mut experimental = egglog_experimental::new_experimental_egraph();

    let mut missing = Vec::new();
    for &name in CORE_SORTS {
        let args = match name {
            "Map" | "Pair" => "i64 String",
            "Set" | "Vec" | "MultiSet" => "i64",
            "UnstableFn" => "(i64) i64",
            _ => {
                if core.get_sort_by_name(name).is_none() {
                    missing.push(format!("Egglog sort {name}"));
                }
                continue;
            }
        };
        core.parse_and_run_program(None, &format!("(sort Check{name} ({name} {args}))"))?;
    }
    for &name in EXPERIMENTAL_SORTS {
        if name == "Maybe" {
            experimental.parse_and_run_program(None, "(sort CheckMaybe (Maybe i64))")?;
        } else if experimental.get_sort_by_name(name).is_none() {
            missing.push(format!("Experimental sort {name}"));
        }
    }

    // Some overloads require equality sorts, nested multisets or functions
    // with particular signatures.
    core.parse_and_run_program(
        None,
        "(sort CheckEq)
         (sort CheckEqVec (Vec CheckEq))
         (sort CheckEqMS (MultiSet CheckEq))
         (sort CheckNestedMS (MultiSet CheckMultiSet))
         (sort Predicate (UnstableFn (i64) Unit))
         (sort Combine (UnstableFn (i64 i64) i64))
         (sort Index (UnstableFn (CheckMultiSet i64) i64))
         (sort Expand (UnstableFn (i64) CheckMultiSet))",
    )?;

    for &name in CORE_PRIMITIVES {
        if core.type_info().get_prims(name).is_none() {
            missing.push(format!("Egglog primitive {name}"));
        }
    }
    for &name in EXPERIMENTAL_PRIMITIVES {
        if experimental.type_info().get_prims(name).is_none() {
            missing.push(format!("Experimental primitive {name}"));
        }
    }
    if !missing.is_empty() {
        return Err(format!("Missing registrations: {}", missing.join(", ")).into());
    }
    println!("Built-in completion names verified against Egglog and Egglog Experimental.");
    Ok(())
}
