use jt_tenancy::Permission;
#[test]
fn ads_tools_are_exact_strict_and_agent_work_scoped() {
    let tools: Vec<_> = jt_mcp::registry()
        .into_iter()
        .filter(|t| t.name.starts_with("jeeta_ads_"))
        .collect();
    let mut names: Vec<_> = tools.iter().map(|t| t.name).collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            "jeeta_ads_ad_preview",
            "jeeta_ads_audience_create",
            "jeeta_ads_audiences_list",
            "jeeta_ads_book_get",
            "jeeta_ads_breakdown",
            "jeeta_ads_campaign_claim",
            "jeeta_ads_campaign_get",
            "jeeta_ads_campaign_move",
            "jeeta_ads_campaign_pause",
            "jeeta_ads_campaign_propose",
            "jeeta_ads_campaign_release",
            "jeeta_ads_campaigns_list",
            "jeeta_ads_invoice_save",
            "jeeta_ads_placement_check",
            "jeeta_ads_placement_controls_get",
            "jeeta_ads_placement_controls_set",
            "jeeta_ads_plan_submit",
            "jeeta_ads_signals_check",
            "jeeta_ads_test_close",
            "jeeta_ads_test_read",
            "jeeta_ads_test_set",
        ]
    );
    for t in &tools {
        assert_eq!(t.permissions, &[Permission::AdsWork], "{}", t.name);
        assert_eq!(
            t.input_schema.as_value()["additionalProperties"],
            false,
            "{}",
            t.name
        );
    }
    // The plan is a closed schema: an unknown field is refused at every level an agent fills.
    let plan = tools
        .iter()
        .find(|t| t.name == "jeeta_ads_plan_submit")
        .unwrap()
        .input_schema
        .as_value()["properties"]["plan"]
        .clone();
    assert_eq!(plan["additionalProperties"], false);
    assert_eq!(
        plan["properties"]["audience"]["additionalProperties"],
        false
    );
    assert_eq!(
        plan["properties"]["ads"]["items"]["additionalProperties"],
        false
    );
    assert_eq!(plan["properties"]["ads"]["maxItems"], 6);
    assert_eq!(plan["properties"]["special_ad_categories"]["maxItems"], 0);
    // A person's decisions have no tool: opening, approving, declining, letting go on, ending,
    // changing the budget.
    for id in [
        "ads.campaign_open",
        "ads.campaign_approve",
        "ads.campaign_decline",
        "ads.campaign_resume",
        "ads.campaign_end",
        "ads.campaign_update",
    ] {
        let row = jt_app::catalog::find(id).unwrap();
        assert!(row.panel_only && row.mcp_tool.is_none(), "{id}");
    }
    // An agent proposes through its tool alone.
    let propose = jt_app::catalog::find("ads.campaign_propose").unwrap();
    assert!(propose.mcp_only && propose.panel_route.is_none());
}
