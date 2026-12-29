use serde_json::json;

use super::server::Server;
use crate::billing::Billing;

const KEYS: [(&str, &str); 3] = [
    ("OPENAI_ADMIN_API_KEY", "openai-admin-secret"),
    ("XAI_MANAGEMENT_API_KEY", "xai-management-secret"),
    ("XAI_TEAM_ID", "team-123"),
];

#[test]
fn costs_and_the_prepaid_balance_are_read_page_by_page() {
    let server = Server::new(|asked| {
        let amount = |value| json!({"results": [{"amount": {"value": value, "currency": "usd"}}]});
        match (asked.path.as_str(), asked.query.get("page")) {
            ("/organization/costs", None) => {
                (200, json!({"data": [amount(json!(12.34))], "has_more": true, "next_page": "p2"}))
            }
            ("/organization/costs", Some(_)) => {
                (200, json!({"data": [amount(json!("0.66"))], "has_more": false}))
            }
            ("/v1/billing/teams/team-123/prepaid/balance", _) => (200, json!({"total": {"val": "-4250"}})),
            _ => (404, json!({})),
        }
    });
    let more: Vec<_> = KEYS.into_iter().chain([("OPENAI_MONTHLY_BUDGET_USD", "100")]).collect();
    let billing = Billing::new(server.settings(&more));
    let answer = billing.read(false);
    let openai = &answer["openai"];
    assert_eq!((&openai["status"], &openai["balance_type"]), (&json!("available"), &json!("estimated")));
    assert_eq!((&openai["spent_month_usd"], &openai["remaining_usd"]), (&json!(13.0), &json!(87.0)));
    assert_eq!(answer["grok"]["credit_balance_usd"], 42.5);
    let asked = server.asked();
    assert_eq!(asked[0].headers["authorization"], "Bearer openai-admin-secret");
    assert_eq!(asked[2].headers["authorization"], "Bearer xai-management-secret");
    assert!(!answer.to_string().contains("secret"));

    billing.read(false);
    assert_eq!(server.asked().len(), 3, "the answer is kept");
    billing.read(true);
    assert_eq!(server.asked().len(), 6);
}

#[test]
fn missing_keys_are_named() {
    let answer = Billing::new(ib_core::testing::settings(&[("XAI_TEAM_ID", "team")])).read(false);
    assert_eq!(answer["openai"]["status"], "setup_required");
    assert_eq!(
        answer["openai"]["setup_fields"],
        json!(["OPENAI_ADMIN_API_KEY", "OPENAI_MONTHLY_BUDGET_USD"])
    );
    assert_eq!(answer["grok"]["setup_fields"], json!(["XAI_MANAGEMENT_API_KEY"]));
}

#[test]
fn a_failure_shows_its_status_but_not_the_services_text() {
    let server = Server::new(|_| (401, json!({"error": {"message": "do-not-expose-this"}})));
    let answer = Billing::new(server.settings(&KEYS)).read(true);
    assert_eq!(answer["openai"]["message"], "OpenAI billing is temporarily unavailable (HTTP 401).");
    assert_eq!(answer["grok"]["message"], "Grok billing is temporarily unavailable (HTTP 401).");
    assert_eq!(answer["grok"]["status"], "error");
    assert!(!answer.to_string().contains("do-not-expose"));
}
