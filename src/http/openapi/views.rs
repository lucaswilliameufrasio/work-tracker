use super::{authenticated_mutation, object, operation};
use serde_json::{Value, json};

pub(super) fn document(document: &mut Value) {
    let uuid = json!({"type":"string","format":"uuid"});
    let filters = object(
        json!({
            "q":{"type":"string"},"priority":{"type":"string"},"due_date":{"type":"string"},
            "issue_type_id":uuid,"status_id":uuid,"assignee_user_id":{"type":"string"},"custom_field":{"type":"string"}
        }),
        &[],
    );
    let mut editable = json!({
        "name":{"type":"string","minLength":1,"maxLength":80},
        "filters":filters,"personal":{"type":"boolean"},"is_default":{"type":"boolean"}
    });
    let revision = json!({"type":"string","pattern":"^[1-9][0-9]*$"});
    let change = object(json!({"expected_version":revision}), &["expected_version"]);
    let mut view = editable.clone();
    view["id"] = uuid.clone();
    view["version"] = revision.clone();
    let schemas = &mut document["components"]["schemas"];
    schemas["SavedViews"] = object(
        json!({
            "views":{"type":"array","items":object(view,&["id","version","name","filters","personal","is_default"])},
            "preferred":{"anyOf":[uuid.clone(),{"type":"null"}]},"manage":{"type":"boolean"}
        }),
        &["views", "preferred", "manage"],
    );
    schemas["SavedViewVersion"] = object(json!({"version":revision}), &["version"]);
    schemas["SavedViewId"] = object(json!({"id":uuid}), &["id"]);
    editable["expected_version"] = json!({"type":"string","pattern":"^(0|[1-9][0-9]*)$"});
    let edit = object(
        editable,
        &[
            "name",
            "filters",
            "personal",
            "is_default",
            "expected_version",
        ],
    );
    let root = "/api/v1/projects/{project_id}/views";
    let mut params = vec![json!({"name":"project_id","in":"path","required":true,"schema":uuid})];
    document["paths"][root] = json!({"get":operation("listSavedViews",Some("SavedViews"),params.clone(),"Project views and the current member's personal views."),"head":operation("listSavedViewsHead",None,params.clone(),"Headers only.")});
    params.push(json!({"name":"view_id","in":"path","required":true,"schema":uuid}));
    for (suffix, id, response, body) in [
        ("", "saveView", "SavedViewVersion", edit),
        ("/selection", "selectView", "SavedViewId", change.clone()),
        ("/removal", "removeView", "SavedViewId", change),
    ] {
        document["paths"][format!("{root}/{{view_id}}{suffix}")] = json!({"put":authenticated_mutation(id,response,"200","Versioned saved view operation.",body,params.clone())});
    }
}
