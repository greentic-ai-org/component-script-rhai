use component_script_rhai::{ComponentResult, describe_payload, handle_invocation};
use serde_json::json;

fn invoke(invocation: serde_json::Value) -> ComponentResult {
    let input = invocation.to_string();
    handle_invocation(&input).expect("invocation should succeed")
}

#[test]
fn describe_mentions_world() {
    let payload = describe_payload();
    let json: serde_json::Value = serde_json::from_str(&payload).expect("describe should be json");
    assert_eq!(
        json["component"]["world"],
        "greentic:component/component@0.6.0"
    );
}

#[test]
fn basic_transform_wraps_output() {
    let invocation = json!({
        "config": { "script": "let name = state.user.name; #{ greeting: \"Hello \" + name }" },
        "payload": {},
        "state": { "user": { "name": "Alice" } },
        "connections": ["next"]
    });

    let result = invoke(invocation);
    assert_eq!(result.payload["output"]["greeting"], "Hello Alice");
    assert!(result.error.is_none());
}

#[test]
fn structured_greentic_routing() {
    let invocation = json!({
        "config": { "script": r#"
            let res = #{};
            res.__greentic = #{ payload: #{ confirmed: true }, out: ["next_node"], err: ["error_node"] };
            res
        "# },
        "payload": {},
        "state": {},
        "connections": ["next_node", "error_node"]
    });

    let result = invoke(invocation);

    let payload = result.payload.clone();
    assert!(result.error.is_none(), "error: {:?}", result.error);
    assert_eq!(
        payload,
        json!({"confirmed": true}),
        "payload: {:?}",
        payload
    );
    let control = result.control.expect("control should be present");
    assert_eq!(control.out.unwrap(), vec!["next_node"]);
    assert_eq!(control.err.unwrap(), vec!["error_node"]);
    assert!(result.error.is_none());
}

#[test]
fn state_mutation_persists_on_error() {
    let invocation = json!({
        "config": { "script": r#"
            state.counter += 1;
            throw "boom";
        "# },
        "payload": {},
        "state": { "counter": 0 },
        "connections": []
    });

    let result =
        handle_invocation(&invocation.to_string()).expect("invocation should return result");

    assert_eq!(result.state_updates["counter"], 1);
    let error = result.error.expect("error expected");
    assert_eq!(error.kind, "ScriptError");
}

#[test]
fn non_serializable_return_falls_back() {
    let invocation = json!({
        "config": { "script": "return || true;" },
        "payload": {},
        "state": {},
        "connections": []
    });

    let result =
        handle_invocation(&invocation.to_string()).expect("invocation should return result");

    let error = result.error.expect("conversion error expected");
    assert_eq!(error.kind, "SerializationError");
    assert_eq!(
        result.payload["error"],
        "Failed to convert Rhai result to JSON"
    );
}

#[test]
fn exact_money_and_quantity_duration_are_counted_once() {
    let result = invoke(json!({
        "config": {"script": r#"
            let billable = decimal_mul(decimal_mul(payload.quantity, payload.usage), payload.months);
            #{billable: billable, amount: decimal_round(decimal_mul(billable, payload.price), 2, "half_even")}
        "#},
        "payload": {"quantity":"3", "usage":"0.1", "months":"12", "price":"0.25"}, "state": {}
    }));
    assert!(result.error.is_none());
    assert_eq!(
        result.payload["output"],
        json!({"billable":"3.6", "amount":"0.90"})
    );
}

#[test]
fn collections_are_dynamic_and_money_is_not_binary_floating_point() {
    for count in [0, 1, 37, 125] {
        let lines: Vec<_> = (0..count).map(|_| json!({"amount":"0.1"})).collect();
        let result = invoke(json!({
            "config": {"script": "let total = \"0\"; for line in payload.lines { total = decimal_add(total, line.amount); } total"},
            "payload": {"lines":lines}, "state":{}
        }));
        assert!(result.error.is_none());
        assert_eq!(
            result.payload["output"],
            rust_decimal::Decimal::new(count, 1).normalize().to_string()
        );
    }
}

#[test]
fn invalid_money_and_unbounded_scripts_fail_explicitly() {
    for script in [
        "decimal_div(\"1\", \"0\")",
        "decimal_mul(\"missing\", \"3\")",
        "decimal_add(0.1, 0.2)",
        "decimal_round(\"1.125\", 2, \"invented\")",
        "loop {}",
        "timestamp()",
        "import \"external\" as external;",
    ] {
        let result = invoke(json!({"config":{"script":script},"payload":{},"state":{}}));
        assert!(result.error.is_some(), "must reject {script}");
    }
}

#[test]
fn money_rounding_policy_is_explicit() {
    let result = invoke(json!({"config":{"script": r#"[
        decimal_round("1.125", 2, "half_even"),
        decimal_round("1.125", 2, "half_away_from_zero"),
        decimal_round("-1.129", 2, "toward_zero")
    ]"#},"payload":{},"state":{}}));
    assert_eq!(result.payload["output"], json!(["1.12", "1.13", "-1.12"]));
}

#[test]
fn out_of_range_input_is_not_silently_wrapped_or_discarded() {
    let result = invoke(
        json!({"config":{"script":"payload.quantity"}, "payload":{"quantity":u64::MAX}, "state":{}}),
    );
    assert!(result.error.is_some());
}

#[test]
fn operation_failures_can_be_collected_without_aborting_the_parent() {
    use component_script_rhai::execute_operation;
    let input = json!({"config":{"script":"decimal_div(\"1\", \"0\")","on_error":"continue"}, "payload":{},"state":{}});
    let output = execute_operation("execute", &input).expect("recoverable calculation");
    assert_eq!(output["status"], "incomplete");
    assert_eq!(output["errors"].as_array().unwrap().len(), 1);
    assert!(execute_operation("invented", &input).is_err());
    let mut fail = input;
    fail["config"]["on_error"] = json!("fail");
    assert!(execute_operation("execute", &fail).is_err());
}

#[test]
fn precision_loss_requires_explicit_rounding() {
    for script in [
        "decimal_div(\"1\", \"3\")",
        "decimal_mul(\"0.0000000000000000000000000001\", \"0.1\")",
        "decimal_add(\"79228162514264337593543950335\", \"1\")",
    ] {
        assert!(
            invoke(json!({"config":{"script":script},"payload":{},"state":{}}))
                .error
                .is_some()
        );
    }
    let result = invoke(json!({"config":{"script": r#"[
        decimal_div_round("1", "3", 2, "half_even"),
        decimal_div_round("1", "8", 2, "half_even"),
        decimal_div_round("-1", "8", 2, "half_away_from_zero"),
        decimal_div_round("1", "6", 2, "toward_zero")
    ]"#}, "payload":{},"state":{}}));
    assert_eq!(
        result.payload["output"],
        json!(["0.33", "0.12", "-0.13", "0.16"])
    );
}

#[test]
fn solution_aggregation_keeps_buckets_separate_and_reports_every_bad_product() {
    let line = |id: &str, currency: &str, status: &str| {
        json!({
            "input":{"product_id":id}, "status":status, "output":{"result":{
                "currency":currency,"calculation_status":"complete",
                "net_contractual_value":"0.1", "estimated_uncommitted_usage_amount":"0.2"
            }}
        })
    };
    let payload = json!({"currency":"QAR", "amount_fields":["net_contractual_value","estimated_uncommitted_usage_amount"],
        "items":[line("a","QAR","complete"),line("b","USD","complete"),line("c","QAR","incomplete"),line("d","QAR","complete")]});
    let output = component_script_rhai::execute_operation("execute", &json!({
        "config":{"script":include_str!("../examples/solution_totals.rhai"),"result_mode":"raw"},
        "payload":payload,"state":{}
    })).unwrap();
    assert_eq!(output["result"]["calculation_status"], "incomplete");
    assert_eq!(output["result"]["totals"]["net_contractual_value"], "0.2");
    assert_eq!(
        output["result"]["totals"]["estimated_uncommitted_usage_amount"],
        "0.4"
    );
    assert_eq!(output["result"]["errors"][0]["product_id"], "b");
    assert_eq!(output["result"]["errors"][1]["product_id"], "c");
    assert_eq!(output["result"]["items"].as_array().unwrap().len(), 4);
}

#[test]
fn manifest_and_node_descriptor_use_the_same_component_identity() {
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../component.manifest.json")).unwrap();
    let describe: serde_json::Value = serde_json::from_str(&describe_payload()).unwrap();
    assert_eq!(manifest["id"], describe["component"]["name"]);
}
