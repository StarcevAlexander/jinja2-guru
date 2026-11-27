use jinja2_guru::render;
use serde_json::Value;
#[test]
fn conformance_with_jinja2_3_1() {
    let raw = include_str!("conformance.json");
    let cases: Vec<Value> = serde_json::from_str(raw).unwrap();
    let mut failures = 0;
    for case in &cases {
        let name = case["name"].as_str().unwrap();
        let source = case["source"].as_str().unwrap();
        let context = &case["context"];
        let expected = &case["result"];
        match render(source, context) {
            Ok(rendered) => {
                if expected["ok"].as_bool() != Some(true) {
                    failures += 1;
                    println!(
                        "{name}: rendered {:?} but jinja2 raised {} ({})",
                        rendered,
                        expected["error"].as_str().unwrap_or("?"),
                        expected["message"].as_str().unwrap_or("")
                    );
                } else {
                    let expected_rendered = expected["rendered"].as_str().unwrap();
                    if rendered != expected_rendered {
                        failures += 1;
                        println!("{name}: expected {expected_rendered:?}\n  mine    {rendered:?}");
                    }
                }
            }
            Err(error) => {
                failures += 1;
                println!(
                    "{name}: render error {error} (jinja2 rendered {:?})",
                    expected["rendered"].as_str().unwrap_or("")
                );
            }
        }
    }
    println!(
        "jinja2 conformance: {} cases, {} failures",
        cases.len(),
        failures
    );
    assert_eq!(failures, 0, "divergences from jinja2 3.1");
}
