use super::lint::{Diagnostic, Segment};
use yaml_rust2::{
    parser::{Event, MarkedEventReceiver, Parser},
    scanner::Marker,
};

struct Span {
    at: Marker,
    key: Option<String>,
    entries: Vec<(Span, Span)>,
    items: Vec<Span>,
}

#[derive(Default)]
struct Events(Vec<(Event, Marker)>);

impl MarkedEventReceiver for Events {
    fn on_event(&mut self, event: Event, mark: Marker) {
        self.0.push((event, mark));
    }
}

fn span(events: &mut std::iter::Peekable<impl Iterator<Item = (Event, Marker)>>) -> Option<Span> {
    let (event, at) = events.next()?;
    let mut node = Span {
        at,
        key: None,
        entries: Vec::new(),
        items: Vec::new(),
    };
    match event {
        Event::Scalar(key, ..) => node.key = Some(key),
        Event::MappingStart(..) => {
            while !matches!(events.peek()?.0, Event::MappingEnd) {
                node.entries.push((span(events)?, span(events)?));
            }
            events.next();
        }
        Event::SequenceStart(..) => {
            while !matches!(events.peek()?.0, Event::SequenceEnd) {
                node.items.push(span(events)?);
            }
            events.next();
        }
        Event::Alias(_) => {}
        _ => return None,
    }
    Some(node)
}

impl Span {
    fn field(&self, field: &str) -> Option<(&Span, &Span)> {
        self.entries
            .iter()
            .find(|(key, _)| key.key.as_deref() == Some(field))
            .map(|(key, value)| (key, value))
    }

    fn location(&self, path: &[Segment], highlight_key: bool) -> Marker {
        let Some((segment, tail)) = path.split_first() else {
            return self.at;
        };
        let field = match segment {
            Segment::Index(index) => {
                return self
                    .items
                    .get(*index)
                    .map_or(self.at, |node| node.location(tail, highlight_key))
            }
            Segment::Key(key) => *key,
            Segment::Field(key) => key,
        };
        if field == "children" && self.field(field).is_none() {
            if let (Some((key, body)), Some((Segment::Index(index), tail))) =
                (self.entries.first(), tail.split_first())
            {
                if let Some((_, steps)) = body.field("steps") {
                    if let Some(child) = steps.items.get(*index) {
                        return child.location(tail, highlight_key);
                    }
                }
                if let Some(spec) = key
                    .key
                    .as_deref()
                    .and_then(|name| super::authoring::component(super::authoring::canonical(name)))
                {
                    let child = spec
                        .properties
                        .iter()
                        .filter(|(_, property)| property.component.is_some())
                        .filter_map(|(field, _)| body.field(field))
                        .nth(*index);
                    if let Some((key, value)) = child {
                        return match tail.split_first() {
                            Some((Segment::Key("parameters"), rest)) => {
                                value.location(rest, highlight_key)
                            }
                            _ => key.at,
                        };
                    }
                }
            }
        }
        let entry = self.field(field).or_else(|| {
            if matches!(field, "parameters" | "component") {
                self.entries.first().map(|(key, value)| (key, value))
            } else {
                None
            }
        });
        match entry {
            Some((key, _)) if tail.is_empty() && (highlight_key || field == "component") => key.at,
            Some((_, value)) => value.location(tail, highlight_key),
            None => self.at,
        }
    }
}

pub(super) fn annotate(source: &[u8], diagnostics: &mut [Diagnostic]) {
    if diagnostics
        .iter()
        .all(|diagnostic| diagnostic.line.is_some() || diagnostic.path.is_empty())
    {
        return;
    }
    let Ok(source) = std::str::from_utf8(source) else {
        return;
    };
    let mut events = Events::default();
    if Parser::new_from_str(source)
        .load(&mut events, false)
        .is_err()
    {
        return;
    }
    let mut events = events
        .0
        .into_iter()
        .skip_while(|(event, _)| matches!(event, Event::StreamStart | Event::DocumentStart))
        .peekable();
    let Some(root) = span(&mut events) else {
        return;
    };
    for diagnostic in diagnostics
        .iter_mut()
        .filter(|item| item.line.is_none() && !item.path.is_empty())
    {
        let marker = root.location(&diagnostic.path, diagnostic.highlight_key.unwrap_or(false));
        diagnostic.line = Some(marker.line());
        diagnostic.column = Some(marker.col() + 1);
    }
}
