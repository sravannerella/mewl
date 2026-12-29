use super::{esc, Map, Mock, Test};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::fmt::Write;

const ROOT: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<mule xmlns="http://www.mulesoft.org/schema/mule/core"
      xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
      xmlns:munit="http://www.mulesoft.org/schema/mule/munit"
      xmlns:munit-tools="http://www.mulesoft.org/schema/mule/munit-tools""##;
const SCHEMAS: &str = r##"
      xsi:schemaLocation="
        http://www.mulesoft.org/schema/mule/core http://www.mulesoft.org/schema/mule/core/current/mule.xsd
        http://www.mulesoft.org/schema/mule/munit http://www.mulesoft.org/schema/mule/munit/current/mule-munit.xsd
        http://www.mulesoft.org/schema/mule/munit-tools http://www.mulesoft.org/schema/mule/munit-tools/current/mule-munit-tools.xsd"##;

fn add_mock(xml: &mut String, test: &Test, mock: &Mock, files: &mut Map<Vec<u8>>) -> Result<()> {
    let processor = if let Some(suffix) = mock.processor.strip_prefix("core:") {
        format!("mule:{suffix}")
    } else {
        mock.processor.clone()
    };
    let fixture = format!(
        "mocks/{}/{}/{}.json",
        mock.functionality, test.name, mock.name
    );
    let read = format!("readUrl('classpath://{fixture}', 'application/json')");
    let value =
        json!({"payload": mock.payload, "attributes": mock.attributes, "error": mock.error});
    files.insert(
        format!("src/test/resources/{fixture}"),
        serde_json::to_vec_pretty(&value)?,
    );
    writeln!(
        xml,
        r##"      <munit-tools:mock-when processor="{}">"##,
        esc(&processor)?
    )?;
    if !mock.attributes.is_empty() {
        writeln!(xml, "        <munit-tools:with-attributes>")?;
        for key in mock.attributes.keys() {
            let literal = key
                .replace('\\', "\\\\")
                .replace('\'', "\\'")
                .replace('$', "\\$");
            writeln!(
                xml,
                r##"          <munit-tools:with-attribute attributeName="{}" whereValue="{}"/>"##,
                esc(key)?,
                esc(&format!("#[{read}.attributes['{literal}']]"))?
            )?;
        }
        writeln!(xml, "        </munit-tools:with-attributes>")?;
    }
    writeln!(xml, "        <munit-tools:then-return>")?;
    if mock.error.is_some() {
        writeln!(
            xml,
            r##"          <munit-tools:error typeId="#[{read}.error]"/>"##
        )?;
    } else {
        writeln!(
            xml,
            r##"          <munit-tools:payload value="#[{read}.payload]" mediaType="application/json"/>"##
        )?;
    }
    writeln!(
        xml,
        "        </munit-tools:then-return>\n      </munit-tools:mock-when>"
    )?;
    Ok(())
}

pub(super) fn suite(test: &Test, port: Option<u16>, files: &mut Map<Vec<u8>>) -> Result<()> {
    let name = format!("mewl-{}", test.name);
    let config = format!("config/mewl/{name}.yaml");
    let field = format!("{name}.case");
    let mut parameters = Map::new();
    for case in &test.cases {
        let fixture = format!("fixtures/mewl/{}/{}.json", test.name, case.name);
        parameters.insert(
            case.name.clone(),
            Map::from([(field.clone(), fixture.clone())]),
        );
        files.insert(
            format!("src/test/resources/{fixture}"),
            serde_json::to_vec_pretty(&json!({
                "input": case.input,
                "headers": case.headers,
                "expectPayload": case.expect.payload.is_some(),
                "expectedPayload": case.expect.payload,
                "expectedStatus": case.expect.status
            }))?,
        );
    }
    files.insert(
        format!("src/test/resources/{config}"),
        serde_yaml::to_string(&parameters)?.into_bytes(),
    );

    let mut xml = ROOT.to_owned();
    if port.is_some() {
        xml.push_str("\n      xmlns:http=\"http://www.mulesoft.org/schema/mule/http\"");
    }
    xml.push_str(SCHEMAS);
    if port.is_some() {
        xml.push_str("\n        http://www.mulesoft.org/schema/mule/http http://www.mulesoft.org/schema/mule/http/current/mule-http.xsd");
    }
    xml.push_str("\">\n");
    writeln!(
        xml,
        r##"  <munit:config name="{name}"><munit:parameterizations file="{config}"/></munit:config>"##
    )?;
    if let Some(port) = port {
        writeln!(
            xml,
            r##"  <http:request-config name="{name}-http"><http:request-connection host="127.0.0.1" port="{port}"/></http:request-config>"##
        )?;
    }
    let kind = if port.is_some() { "e2e" } else { "unit" };
    writeln!(xml, r##"  <munit:test name="{name}" tags="{kind}">"##)?;
    if port.is_some() {
        writeln!(
            xml,
            r##"    <munit:enable-flow-sources><munit:enable-flow-source value="{}"/></munit:enable-flow-sources>"##,
            esc(&test.flow)?
        )?;
    }
    writeln!(xml, "    <munit:behavior>")?;
    for mock in &test.mocks {
        add_mock(&mut xml, test, mock, files)?;
    }
    writeln!(xml, "    </munit:behavior>\n    <munit:execution>")?;
    writeln!(
        xml,
        r##"      <set-variable variableName="mewlTestCase" value="#[readUrl('classpath://' ++ p('{field}'), 'application/json')]"/>"##
    )?;
    if let Some(http) = &test.http {
        writeln!(
            xml,
            r##"      <http:request config-ref="{name}-http" method="{}" path="{}" outputMimeType="application/octet-stream">"##,
            http.method,
            esc(&http.path)?
        )?;
        writeln!(
            xml,
            r##"        <http:body>#[if (vars.mewlTestCase.input == null) null else write(vars.mewlTestCase.input, 'application/json')]</http:body>
        <http:headers>#[{{'Content-Type': 'application/json'}} ++ vars.mewlTestCase.headers]</http:headers>
        <http:response-validator><http:success-status-code-validator values="200..599"/></http:response-validator>
      </http:request>"##
        )?;
    } else {
        writeln!(
            xml,
            r##"      <set-payload value="#[vars.mewlTestCase.input]" mimeType="application/java"/>"##
        )?;
        writeln!(xml, r##"      <flow-ref name="{}"/>"##, esc(&test.flow)?)?;
    }
    writeln!(xml, "    </munit:execution>\n    <munit:validation>")?;
    if test.cases.iter().any(|case| case.expect.status.is_some()) {
        writeln!(
            xml,
            r##"      <munit-tools:assert-equals actual="#[if (vars.mewlTestCase.expectedStatus == null) null else attributes.statusCode]" expected="#[vars.mewlTestCase.expectedStatus]" message="HTTP status"/>"##
        )?;
    }
    if test.cases.iter().any(|case| case.expect.payload.is_some()) {
        let actual = if port.is_some() {
            "read(payload, 'application/json')"
        } else {
            "payload"
        };
        writeln!(
            xml,
            r##"      <munit-tools:assert-equals actual="#[if (vars.mewlTestCase.expectPayload) {actual} else null]" expected="#[vars.mewlTestCase.expectedPayload]" message="Expected payload"/>"##
        )?;
    }
    writeln!(xml, "    </munit:validation>\n  </munit:test>\n</mule>")?;
    roxmltree::Document::parse(&xml)
        .with_context(|| format!("Generated MUnit XML for {}", test.name))?;
    files.insert(format!("src/test/munit/{name}.xml"), xml.into_bytes());
    Ok(())
}

pub(super) fn postman_group(test: &Test, port: u16) -> Value {
    let http = test.http.as_ref().expect("HTTP suite");
    let items: Vec<_> = test.cases.iter().map(|case| {
        let mut headers = case.headers.clone();
        if !case.input.is_null() && !headers.keys().any(|key| key.eq_ignore_ascii_case("Content-Type")) {
            headers.insert("Content-Type".into(), "application/json".into());
        }
        let headers: Vec<_> = headers.iter().map(|(key,value)| json!({"key":key,"value":value})).collect();
        let mut request = json!({
            "method": http.method,
            "header": headers,
            "url": {
                "raw": format!("http://127.0.0.1:{port}{}", http.path),
                "protocol": "http", "host": ["127", "0", "0", "1"], "port": port.to_string(),
                "path": http.path.trim_start_matches('/').split('/').collect::<Vec<_>>()
            }
        });
        if !case.input.is_null() {
            request["body"] = json!({"mode":"raw","raw": serde_json::to_string_pretty(&case.input).expect("JSON payload"),"options":{"raw":{"language":"json"}}});
        }
        let mut script = Vec::new();
        if let Some(status) = case.expect.status {
            script.push(format!("pm.test('Expected HTTP status', function () {{ pm.response.to.have.status({status}); }});"));
        }
        if let Some(payload) = &case.expect.payload {
            script.push(format!("pm.test('Expected JSON payload', function () {{ pm.expect(pm.response.json()).to.deep.equal({payload}); }});"));
        }
        json!({"name": case.name, "request": request, "event": [{"listen":"test","script":{"type":"text/javascript","exec":script}}]})
    }).collect();
    json!({"name":test.name,"item":items})
}

pub(super) fn collection(groups: Vec<Value>) -> Value {
    json!({
        "info": {
            "name": "Mewl HTTP tests",
            "description": "Requests for a running local test application. MUnit mocks are scoped to MUnit execution.",
            "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
        },
        "item": groups
    })
}
