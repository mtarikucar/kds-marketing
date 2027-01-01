//! Module tool discovery is strict and does not grant underlying operation permissions.
use jt_tenancy::Permission;

#[test]
fn module_tools_are_discoverable_with_strict_schemas_and_explicit_permissions() {
    let tools: Vec<_> = jt_mcp::registry()
        .into_iter()
        .filter(|tool| tool.name.starts_with("jeeta_modules_"))
        .collect();
    assert_eq!(tools.len(), 19);
    for tool in tools {
        assert_eq!(tool.input_schema.as_value()["additionalProperties"], false);
        // Whoever works with a record fills its fields; the use case asks for the module's own.
        if tool.name == "jeeta_modules_field_values_save" {
            assert_eq!(tool.permissions, jt_app::usecases::own_fields::ANY_WORK);
            continue;
        }
        assert_eq!(
            tool.permissions,
            &[
                if matches!(
                    tool.name,
                    "jeeta_modules_list"
                        | "jeeta_modules_guide"
                        | "jeeta_modules_quality"
                        | "jeeta_modules_fields"
                        | "jeeta_modules_versions"
                        | "jeeta_modules_copies"
                        | "jeeta_modules_copy_do"
                ) {
                    Permission::WorkspaceRead
                } else {
                    Permission::CapabilitiesManage
                }
            ],
        );
    }
}
