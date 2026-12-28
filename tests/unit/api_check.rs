use super::*;

fn catalog() -> Vec<Ruleset> {
    serde_yaml::from_str(CATALOG).unwrap()
}

fn evaluation(catalog: &[Ruleset]) -> Evaluation {
    Evaluation {
        dialect: "OAS 3.0".into(),
        results: catalog
            .iter()
            .map(|set| (set.id.clone(), Vec::new()))
            .collect(),
    }
}

#[test]
fn example_policy_lists_every_published_rule_once() {
    let catalog = catalog();
    let policy: Policy = serde_yaml::from_str(include_str!("../../api-checks.yaml")).unwrap();
    validate_policy(&policy, &catalog).unwrap();
    let counts: Vec<_> = catalog.iter().map(|set| set.rules.len()).collect();
    assert_eq!(counts, [9, 40, 3, 2, 13]);
    let unique: BTreeSet<_> = catalog
        .iter()
        .flat_map(|set| set.rules.iter().map(|rule| (&set.id, &rule.id)))
        .collect();
    assert_eq!(unique.len(), 67);
    for set in &catalog {
        assert_eq!(policy.rules[&set.id].len(), set.rules.len());
        for rule in &set.rules {
            assert!(policy.rules[&set.id][&rule.id]);
        }
    }
}

#[test]
fn every_published_rule_can_pass_fail_or_be_disabled() {
    let catalog = catalog();
    for set in &catalog {
        let mut source = serde_yaml::Mapping::new();
        let mut definitions = serde_yaml::Mapping::new();
        for severity in SEVERITIES {
            let ids: Vec<_> = set
                .rules
                .iter()
                .filter(|rule| rule.severity == severity)
                .map(|rule| &rule.id)
                .collect();
            source.insert(severity.into(), serde_yaml::to_value(ids).unwrap());
        }
        for rule in &set.rules {
            definitions.insert(rule.id.as_str().into(), Value::Null);
        }
        source.insert("validations".into(), Value::Mapping(definitions));
        let source = serde_yaml::to_string(&source).unwrap();

        for rule in &set.rules {
            let mut policy = Policy {
                spec: None,
                application: None,
                exchange: true,
                api_rules: Vec::new(),
                application_rules: Vec::new(),
                rules: BTreeMap::new(),
            };
            let mut result = evaluation(&catalog);
            let find = |rows: Vec<Outcome<'_>>| {
                rows.into_iter()
                    .find(|row| row.ruleset == set.id && row.rule == rule.id)
                    .map(|row| (row.status, row.findings))
                    .unwrap()
            };
            assert_eq!(
                find(report(&policy, &catalog, &result).unwrap()),
                (Status::Pass, 0),
                "{}",
                rule.id
            );
            result
                .results
                .get_mut(&set.id)
                .unwrap()
                .extend([rule.id.clone(), rule.id.clone()]);
            assert_eq!(
                find(report(&policy, &catalog, &result).unwrap()),
                (Status::Fail, 2),
                "{}",
                rule.id
            );
            policy
                .rules
                .insert(set.id.clone(), BTreeMap::from([(rule.id.clone(), false)]));
            result.results.get_mut(&set.id).unwrap().clear();
            assert_eq!(
                find(report(&policy, &catalog, &result).unwrap()),
                (Status::Skip, 0),
                "{}",
                rule.id
            );
            let filtered: Value =
                serde_yaml::from_str(&filtered_profile(set, &policy, &source).unwrap()).unwrap();
            assert_eq!(
                filtered["validations"].as_mapping().unwrap().len(),
                set.rules.len() - 1
            );
            assert!(!filtered["validations"]
                .as_mapping()
                .unwrap()
                .contains_key(&rule.id));
            assert!(filtered[&rule.severity]
                .as_sequence()
                .unwrap()
                .iter()
                .all(|entry| entry.as_str() != Some(rule.id.as_str())));
        }
    }
}

#[test]
fn unknown_rules_invalid_reports_and_wrong_dialect_are_distinct() {
    let catalog = catalog();
    let mut policy = Policy {
        spec: None,
                application: None,
                exchange: true,
                api_rules: Vec::new(),
                application_rules: Vec::new(),
        rules: BTreeMap::new(),
    };
    let mut observed = evaluation(&catalog);
    observed.results.remove("openapi-best-practices");
    assert!(report(&policy, &catalog, &observed).is_err());
    observed.dialect = "RAML 1.0".into();
    let rows = report(&policy, &catalog, &observed).unwrap();
    assert_eq!(
        rows.iter()
            .filter(|row| row.reason == Some("requires OpenAPI"))
            .count(),
        13
    );
    policy.rules.insert(
        "https-enforcement".into(),
        BTreeMap::from([("typo".into(), true)]),
    );
    assert!(validate_policy(&policy, &catalog).is_err());
}

#[test]
#[ignore = "installs the pinned Node evaluator and loads the real Exchange profiles"]
fn real_exchange_profiles_return_every_rule_for_raml_and_oas() {
    let catalog = catalog();
    let stage = tempfile::tempdir().unwrap();
    let root = stage.path().canonicalize().unwrap();
    let policy = Policy {
        spec: None,
                application: None,
                exchange: true,
                api_rules: Vec::new(),
                application_rules: Vec::new(),
        rules: BTreeMap::new(),
    };
    for (name, source, skip) in [
        ("api.raml", "#%RAML 1.0\ntitle: Sample\nbaseUri: https://example.com\n/health:\n  get:\n    responses:\n      200:\n", 13),
        ("api.yaml", "openapi: '3.0.3'\ninfo: {title: Sample, version: v1}\nservers: [{url: 'http://example.com'}]\npaths:\n  /health:\n    get:\n      responses:\n        '200': {description: OK}\n", 0),
    ] {
        let path = root.join(name);
        fs::write(&path, source).unwrap();
        let evaluated = evaluate(&path, &root, &policy, &catalog).unwrap();
        let rows = report(&policy, &catalog, &evaluated).unwrap();
        assert_eq!(rows.len(), 67);
        assert_eq!(rows.iter().filter(|row| row.status == Status::Skip).count(), skip);
        let https = rows.iter().find(|row| row.ruleset == "https-enforcement" && row.rule == "use-https-for-urls").unwrap();
        assert_eq!(https.status, if skip == 0 { Status::Fail } else { Status::Pass });
        let duplicate = rows.iter().filter(|row| row.rule == "use-https-for-scheme-protocol").count();
        assert_eq!(duplicate, 2);
    }
}
