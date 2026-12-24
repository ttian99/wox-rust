fn main() {
    let request: serde_json::Value = serde_json::from_reader(std::io::stdin()).unwrap();
    assert_eq!(request["version"], 1);
    let query = request["query"].as_str().unwrap();
    #[cfg(debug_assertions)]
    match query {
        "__timeout" => std::thread::sleep(std::time::Duration::from_secs(5)),
        "__large" => {
            print!("{}", "x".repeat(70000));
            return;
        }
        _ => {}
    }
    println!(
        "{}",
        serde_json::json!({"items":[{"title":"Echo","text":query}]})
    );
}
