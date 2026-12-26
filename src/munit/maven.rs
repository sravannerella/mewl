use anyhow::{Context, Result};
use roxmltree::Node;

fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.children().find(|item| item.has_tag_name(name))
}

fn matches(node: Node<'_, '_>, group: &str, artifact: &str) -> bool {
    child(node, "groupId")
        .and_then(|item| item.text())
        .map(str::trim)
        == Some(group)
        && child(node, "artifactId")
            .and_then(|item| item.text())
            .map(str::trim)
            == Some(artifact)
}

fn append(xml: &str, node: Node<'_, '_>, content: &str) -> Result<String> {
    let range = node.range();
    let mut result = xml.to_owned();
    let source = &xml[range.clone()];
    if source.ends_with("/>") {
        let name = source[1..]
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .context("Missing Maven element name")?;
        result.replace_range(range.end - 2..range.end, &format!(">{content}</{name}>"));
    } else {
        let start = source
            .rfind("</")
            .context("Missing Maven element end tag")?;
        result.insert_str(range.start + start, content);
    }
    Ok(result)
}

pub(super) fn test_pom(source: &str, version: Option<&str>) -> Result<String> {
    let parsed = roxmltree::Document::parse(source)?;
    let root = parsed.root_element();
    let dependencies = child(root, "dependencies");
    let existing_version = dependencies
        .into_iter()
        .flat_map(|node| node.children())
        .find(|node| matches(*node, "com.mulesoft.munit", "munit-runner"))
        .or_else(|| {
            child(root, "build")
                .and_then(|node| child(node, "plugins"))
                .into_iter()
                .flat_map(|node| node.children())
                .find(|node| matches(*node, "com.mulesoft.munit.tools", "munit-maven-plugin"))
        })
        .and_then(|node| child(node, "version"))
        .and_then(|node| node.text())
        .map(str::trim)
        .filter(|text| !text.is_empty());
    let version = super::esc(version.or(existing_version).unwrap_or("3.3.0"))?;
    let additions = ["munit-runner", "munit-tools"].into_iter().filter(|artifact| {
        !dependencies.into_iter().flat_map(|node| node.children()).any(|node| matches(node, "com.mulesoft.munit", artifact))
    }).map(|artifact| format!(
        "\n    <dependency>\n      <groupId>com.mulesoft.munit</groupId>\n      <artifactId>{artifact}</artifactId>\n      <version>{version}</version>\n      <classifier>mule-plugin</classifier>\n      <scope>test</scope>\n    </dependency>\n"
    )).collect::<String>();
    let mut pom = if additions.is_empty() {
        source.to_owned()
    } else if let Some(dependencies) = dependencies {
        append(source, dependencies, &additions)?
    } else {
        append(
            source,
            root,
            &format!("\n  <dependencies>{additions}  </dependencies>\n"),
        )?
    };
    let parsed = roxmltree::Document::parse(&pom)?;
    let root = parsed.root_element();
    let build = child(root, "build");
    let plugins = build.and_then(|build| child(build, "plugins"));
    let plugin = plugins
        .into_iter()
        .flat_map(|plugins| plugins.children())
        .find(|node| matches(*node, "com.mulesoft.munit.tools", "munit-maven-plugin"));
    let execution = r#"
          <execution>
            <id>mewl-munit-tests</id>
            <phase>test</phase>
            <goals><goal>test</goal></goals>
          </execution>
        "#;
    if let Some(plugin) = plugin {
        let executions = child(plugin, "executions");
        let has_test = executions
            .into_iter()
            .flat_map(|node| node.children())
            .filter_map(|item| child(item, "goals"))
            .flat_map(|goals| goals.children())
            .any(|node| node.has_tag_name("goal") && node.text().map(str::trim) == Some("test"));
        if !has_test {
            pom = if let Some(executions) = executions {
                append(&pom, executions, execution)?
            } else {
                append(
                    &pom,
                    plugin,
                    &format!("<executions>{execution}</executions>"),
                )?
            };
        }
    } else {
        let plugin = format!(
            r#"
      <plugin>
        <groupId>com.mulesoft.munit.tools</groupId>
        <artifactId>munit-maven-plugin</artifactId>
        <version>{version}</version>
        <executions>{execution}</executions>
      </plugin>
    "#
        );
        pom = if let Some(plugins) = plugins {
            append(&pom, plugins, &plugin)?
        } else if let Some(build) = build {
            append(&pom, build, &format!("<plugins>{plugin}</plugins>"))?
        } else {
            append(
                &pom,
                root,
                &format!("<build><plugins>{plugin}</plugins></build>"),
            )?
        };
    }
    super::project::validate_pom(pom.as_bytes())?;
    Ok(pom)
}
