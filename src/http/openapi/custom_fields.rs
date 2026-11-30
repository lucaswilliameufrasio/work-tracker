use super::{authenticated_mutation, object, operation};
use serde_json::{Value, json};
pub(super) fn document(doc: &mut Value) {
    let uuid = json!({"type":"string","format":"uuid"});
    let values = json!({"type":"object","additionalProperties":{"anyOf":[{"type":"string"},{"type":"boolean"},{"type":"array","items":uuid},{"type":"null"}]}});
    let option = object(
        json!({"id":uuid,"name":{"type":"string"},"archived":{"type":"boolean"}}),
        &["id", "name", "archived"],
    );
    let fields = json!({"name":{"type":"string"},"kind":{"type":"string","enum":["text","integer","date","boolean","single_choice","multiple_choice"]},"required":{"type":"boolean"},"visible_on_card":{"type":"boolean"},"archived":{"type":"boolean"},"options":{"type":"array","items":option}});
    let required = [
        "name",
        "kind",
        "required",
        "visible_on_card",
        "archived",
        "options",
    ];
    let mut edit = object(fields.clone(), &required);
    edit["properties"]["expected_version"] = json!({"type":"string"});
    edit["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("expected_version"));
    let mut record = object(fields, &required);
    for (key, schema) in [("id", uuid.clone()), ("version", json!({"type":"string"}))] {
        record["properties"][key] = schema;
        record["required"].as_array_mut().unwrap().push(json!(key));
    }
    let schemas = &mut doc["components"]["schemas"];
    schemas["CustomFieldCatalog"] = object(
        json!({"fields":{"type":"array","items":record},"edit":{"type":"boolean"},"manage":{"type":"boolean"}}),
        &["fields", "edit", "manage"],
    );
    schemas["CustomFieldValues"] = object(
        json!({"version":{"type":"string"},"values":values,"trashed":{"type":"boolean"},"open":{"type":"boolean"}}),
        &["version", "values", "trashed", "open"],
    );
    schemas["CustomFieldVersion"] = object(json!({"version":{"type":"string"}}), &["version"]);
    schemas["BoardCard"]["properties"]["custom_fields"] = json!({"type":"array","maxItems":2,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"string"}}});
    let root = "/api/v1/projects/{project_id}";
    let params = vec![json!({"name":"project_id","in":"path","required":true,"schema":uuid})];
    let mut field_params = params.clone();
    field_params.push(json!({"name":"field_id","in":"path","required":true,"schema":uuid}));
    let mut issue_params = params.clone();
    issue_params.push(
        json!({"name":"issue_number","in":"path","required":true,"schema":super::decimal_i64()}),
    );
    for (suffix, id, response, p) in [
        ("/fields", "listCustomFields", "CustomFieldCatalog", &params),
        (
            "/issues/{issue_number}/fields",
            "getCustomValues",
            "CustomFieldValues",
            &issue_params,
        ),
    ] {
        doc["paths"][format!("{root}{suffix}")] = json!({"get":operation(id,Some(response),p.clone(),"Project-scoped custom fields."),"head":operation(&format!("{id}Head"),None,p.clone(),"Headers only.")});
    }
    doc["paths"][format!("{root}/fields/{{field_id}}")]["put"] = authenticated_mutation(
        "saveCustomField",
        "CustomFieldVersion",
        "200",
        "Update a custom field definition.",
        edit,
        field_params,
    );
    doc["paths"][format!("{root}/issues/{{issue_number}}/fields")]["put"] = authenticated_mutation(
        "editCustomValues",
        "CustomFieldVersion",
        "200",
        "Update custom field values with expected issue version.",
        object(
            json!({"expected_version":{"type":"string"},"values":values}),
            &["expected_version", "values"],
        ),
        issue_params,
    );
    for (suffix, method) in [("/issues", "post"), ("/issues/{issue_number}/move", "post")] {
        doc["paths"][format!("{root}{suffix}")][method]["requestBody"]["content"]["application/json"]
            ["schema"]["properties"]["custom_fields"] = values.clone();
    }
}
