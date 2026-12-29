"""Run with the Mule Runtime extension model JAR used by src/loader/pom.xml."""
import argparse
import collections
import json
import pathlib
import xml.etree.ElementTree as ET
import zipfile

parser = argparse.ArgumentParser(description="Refresh the bundled Mule core model")
parser.add_argument("runtime_jar", type=pathlib.Path)
parser.add_argument("--ee-jar", type=pathlib.Path)
args = parser.parse_args()
with zipfile.ZipFile(args.runtime_jar) as jar:
    schema = ET.fromstring(jar.read("META-INF/mule-core-common.xsd"))
XSD = '{http://www.w3.org/2001/XMLSchema}'
kind = lambda node: node.tag.removeprefix(XSD)
local = lambda value: value.rsplit(':', 1)[-1]
def catalog(schema, prefix, external=None, external_substitutions=None):
    tables = collections.defaultdict(dict)
    for node in schema:
        if node.get('name'):
            tables[kind(node)][node.get('name')] = node

    external_tables = collections.defaultdict(dict)
    if external is not None:
        for node in external:
            if node.get('name'):
                external_tables[kind(node)][node.get('name')] = node
    external_nodes = set(external.iter()) if external is not None else set()
    globals = tables['element']
    concrete = {name: e for name, e in globals.items() if e.get('abstract') != 'true'}
    ancestors = {}
    for name, element in concrete.items():
        ancestors[name] = []
        while group := element.get('substitutionGroup'):
            group = local(group)
            parent = globals.get(group)
            if parent is None:
                parent = external_tables['element'].get(group)
            if parent is None or group in ancestors[name]:
                break
            ancestors[name].append(group)
            element = parent
    substitutions = {f'{prefix}:{name}': [f'{prefix}:{child}' for child in sorted(concrete) if name in ancestors[child]]
                     for name, element in sorted(globals.items()) if element.get('abstract') == 'true'}
    substitutions = {name: children for name, children in substitutions.items() if children}
    types = tables['complexType']
    simple = tables['simpleType']

    def build(element, role='child', visiting=frozenset()):
        if element in visiting:
            return {'role': role}
        visiting = visiting | {element}
        params, nested = {}, {}
        required, optional, children, required_children = [], [], [], []
        has_text = False
        def shape(node, seen=frozenset(), mandatory=True):
            nonlocal has_text
            if node in seen:
                return
            seen = seen | {node}
            tag = kind(node)
            ref = local(node.get('base' if tag in ('extension','restriction') else 'type',''))
            declared_type = types.get(ref)
            if declared_type is None:
                declared_type = external_tables['complexType'].get(ref)
            if declared_type is not None:
                shape(declared_type, seen, mandatory)
            elif ref in simple or ref in external_tables['simpleType'] or (
                    node.get('type', '').startswith('xsd:') and tag == 'element'):
                has_text = True
            if prefix == 'ee' and node.get('mixed') == 'true':
                has_text = True
            if tag in ('sequence','choice','all'):
                alternatives = tag == 'choice' and sum(kind(n) in ('element','sequence','choice','all') for n in node) > 1
                mandatory = mandatory and node.get('minOccurs') != '0' and not alternatives
            for child in node:
                tag = kind(child)
                if tag in ('sequence','choice','all','complexType','complexContent','restriction','extension','simpleContent'):
                    shape(child, seen, mandatory)
                elif tag == 'attribute' and child.get('name'):
                    name = child.get('name')
                    for names in (required, optional):
                        if name in names:
                            names.remove(name)
                    if child.get('use') == 'prohibited':
                        params.pop(name, None)
                        continue
                    (required if child.get('use') == 'required' else optional).append(name)
                    typ = local(child.get('type', ''))
                    flags = {}
                    restriction = simple.get(typ)
                    settings = [] if restriction is None else list(restriction.iter(XSD+'enumeration'))
                    settings.extend(child.iter(XSD+'enumeration'))
                    choices = list(dict.fromkeys(x.get('value') for x in settings))
                    if not choices and typ.lower().endswith('boolean'):
                        choices = ['true','false']
                    if child.get('fixed') is not None:
                        choices = [child.get('fixed')]
                    if choices:
                        flags['choices'] = choices
                    default = child.get('default', child.get('fixed'))
                    if default is not None:
                        flags['default'] = default
                    if prefix == 'ee':
                        flags['type'] = ('Boolean' if typ.lower().endswith('boolean') else
                                         'Number' if typ.lower().endswith(('int', 'long', 'double', 'float')) else
                                         'String')
                        documentation = child.find(f'{XSD}annotation/{XSD}documentation')
                        if documentation is not None:
                            flags['description'] = ' '.join(''.join(documentation.itertext()).split())
                    if flags:
                        params[name] = flags
                elif tag == 'element' and child.get('maxOccurs') != '0':
                    name = child.get('name')
                    if name:
                        child_prefix = 'core' if child in external_nodes else prefix
                        entries = [f'{child_prefix}:{name}']
                        nested[entries[0]] = build(child, visiting=visiting)
                    else:
                        reference = child.get('ref', '')
                        name = local(reference)
                        if not name:
                            continue
                        if prefix == 'ee' and (reference.startswith('mule:') or child in external_nodes):
                            key = f'core:{name}'
                            entries = external_substitutions.get(key, [key] if name in external_tables['element']
                                                                 and external_tables['element'][name].get('abstract') != 'true' else [])
                        else:
                            key = f'{prefix}:{name}'
                            entries = substitutions.get(key, [key] if name in concrete else [])
                    for entry in entries:
                        if entry not in children:
                            children.append(entry)
                    if mandatory and child.get('minOccurs') != '0' and len(entries) == 1 and entries[0] not in required_children:
                        required_children.extend(entries)
        shape(element)
        result = {'role':role}
        for name,value in dict(required=required,optional=optional,parameters=params,children=children,
                               required_children=required_children,children_by_element=nested,allows_text=has_text).items():
            if value:
                result[name] = value
        return result

    def role(name):
        groups=ancestors[name]
        if prefix == 'core' and name == 'error-handler':
            return 'config'
        if 'abstract-message-source' in groups:
            return 'source'
        if 'abstract-shared-extension' in groups or (prefix == 'ee' and 'abstract-caching-strategy' in groups):
            return 'config'
        if any(x in groups for x in ('abstract-message-processor','abstract-operator','abstract-router','abstract-flow-construct')):
            return 'processor'
        return 'child'

    components = {name: build(e, role(name)) for name,e in sorted(concrete.items())}
    if prefix == 'core':
        components["reconnection"]["parameters"]["failsDeployment"]["description"] = (
            "Fail deployment if the connection test still fails after retries."
        )
        for name in ("reconnect", "reconnect-forever"):
            components[name]["parameters"]["blocking"]["description"] = (
                "Retry on the current thread when true. Use a separate scheduler when false."
            )
            components[name]["parameters"]["frequency"]["description"] = "Milliseconds between retry attempts."
        components["reconnect"]["parameters"]["count"]["description"] = "Maximum number of retry attempts."
    else:
        # Preserve direct model lookups for the nested Transform elements exposed by older releases.
        transform = components['transform']['children_by_element']
        for container in ('message', 'variables'):
            rule = transform[f'ee:{container}']
            components[container] = rule
            for name, child in rule.get('children_by_element', {}).items():
                if name.startswith('ee:'):
                    components[local(name)] = child
    return components, substitutions


def write_catalog(prefix, components, substitutions):
    output = pathlib.Path(__file__).with_name(f"{prefix}-elements.json")
    with output.open('w') as f:
        f.write('{\n  "components": {\n')
        f.write(',\n'.join('    '+json.dumps(name)+': '+json.dumps(rule,ensure_ascii=False) for name,rule in components.items()))
        f.write('\n  },\n  "substitutions": {\n')
        f.write(',\n'.join('    '+json.dumps(name)+': '+json.dumps(children,ensure_ascii=False) for name,children in substitutions.items()))
        f.write('\n  }\n}\n')
    print(len(components), len(substitutions), output.stat().st_size)

core_components, core_substitutions = catalog(schema, 'core')
write_catalog('core', core_components, core_substitutions)
if args.ee_jar:
    with zipfile.ZipFile(args.ee_jar) as jar:
        ee_schema = ET.fromstring(jar.read("META-INF/mule-ee.xsd"))
    write_catalog('ee', *catalog(ee_schema, 'ee', schema, core_substitutions))
