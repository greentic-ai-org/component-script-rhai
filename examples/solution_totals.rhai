// Input is the flow.foreach result's items, requested amount_fields and currency.
// Each child ends on execute/result_mode raw and returns its estimate under result.
let totals = #{};
for field in payload.amount_fields { totals[field] = "0"; }
let errors = [];
let count = 0;
for item in payload.items {
    let product_id = item.input.product_id;
    if item.status != "complete" {
        errors.push(#{product_id: product_id, reason: "Product calculation failed"});
        continue;
    }
    let estimate = item.output.result;
    if estimate.calculation_status != "complete" {
        errors.push(#{product_id: product_id, reason: "Product estimate is incomplete"});
        continue;
    }
    if estimate.currency != payload.currency {
        errors.push(#{product_id: product_id, reason: "Currency mismatch"});
        continue;
    }
    let valid = true;
    for field in payload.amount_fields {
        if !estimate.contains(field) {
            valid = false;
        } else {
            try { decimal_cmp(estimate[field], "0"); } catch (err) { valid = false; }
        }
    }
    if !valid {
        errors.push(#{product_id: product_id, reason: "Missing or invalid amount"});
        continue;
    }
    for field in payload.amount_fields { totals[field] = decimal_add(totals[field], estimate[field]); }
    count += 1;
}
#{calculation_status: if errors.is_empty() { "complete" } else { "incomplete" },
  currency: payload.currency, totals: totals, errors: errors,
  priced_product_count: count, product_count: payload.items.len(), items: payload.items}
