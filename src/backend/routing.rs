//! Which Linux outputs may be offered as mirrors. Pure logic, unit-tested.
//!
//! On Linux an "output" can be a software effect or a combined device that plays into
//! another output. Mirroring to one that ends up in the source would feed the source its
//! own sound (a howling loop), and mirroring to one the source already plays into would
//! play everything twice. [`offered`] leaves both out.

use std::collections::HashSet;

/// Sinks and streams that belong together: a filter's input sink and its output
/// stream, or both ends of a loopback.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Group {
    /// PipeWire `node.link-group`.
    Link(String),
    /// PulseAudio module index.
    Module(u32),
}

#[derive(Debug, Clone, Default)]
pub struct SinkNode {
    pub index: u32,
    pub name: String,
    pub groups: Vec<Group>,
    /// WirePlumber "smart filter": inserted in front of a real device automatically.
    pub smart_filter: bool,
}

/// Something that plays into (or records the monitor of) a sink.
#[derive(Debug, Clone, Default)]
pub struct StreamNode {
    pub sink: u32,
    pub groups: Vec<Group>,
}

#[derive(Debug, Clone, Default)]
pub struct Graph {
    pub sinks: Vec<SinkNode>,
    /// Streams playing into a sink.
    pub playing: Vec<StreamNode>,
    /// Streams recording a sink's monitor.
    pub recording: Vec<StreamNode>,
}

fn share(a: &[Group], b: &[Group]) -> bool {
    a.iter().any(|g| b.contains(g))
}

impl Graph {
    /// Sinks that `sink` plays into directly.
    fn next(&self, sink: &SinkNode) -> Vec<u32> {
        let mut groups = sink.groups.clone();
        for r in self.recording.iter().filter(|r| r.sink == sink.index) {
            groups.extend(r.groups.iter().cloned());
        }
        self.playing
            .iter()
            .filter(|p| p.sink != sink.index && share(&p.groups, &groups))
            .map(|p| p.sink)
            .collect()
    }

    /// Every sink that hears what is played on `from` (not counting itself).
    pub fn reachable(&self, from: u32) -> HashSet<u32> {
        let mut seen = HashSet::new();
        let mut todo = vec![from];
        while let Some(i) = todo.pop() {
            let Some(sink) = self.sinks.iter().find(|s| s.index == i) else {
                continue;
            };
            for n in self.next(sink) {
                if n != from && seen.insert(n) {
                    todo.push(n);
                }
            }
        }
        seen
    }

    pub fn find(&self, name: &str) -> Option<&SinkNode> {
        self.sinks.iter().find(|s| s.name == name)
    }

    /// May the app list `sink`, given the default output?
    pub fn offered(&self, sink: &SinkNode, default: Option<&str>) -> bool {
        if default == Some(sink.name.as_str()) {
            return true;
        }
        // Easy Effects moves every app to its own sink and plays into the default
        // output through links that are not visible as streams.
        if sink.smart_filter || sink.name == "easyeffects_sink" || sink.name.starts_with("pulseeffects") {
            return false;
        }
        let Some(source) = default.and_then(|d| self.find(d)) else {
            return true;
        };
        !self.reachable(sink.index).contains(&source.index) && !self.reachable(source.index).contains(&sink.index)
    }

    /// Did a stream opened for `wanted` end up in the right place? Landing on a smart
    /// filter that plays into `wanted` is fine; anything else (usually the default
    /// output, after a device vanished) is not.
    pub fn is_placed(&self, wanted: &str, landed: &str) -> bool {
        if wanted == landed {
            return true;
        }
        match (self.find(wanted), self.find(landed)) {
            (Some(w), Some(l)) => l.smart_filter && self.reachable(l.index).contains(&w.index),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(s: &str) -> Vec<Group> {
        vec![Group::Link(s.into())]
    }
    fn sink(index: u32, name: &str, groups: Vec<Group>, smart_filter: bool) -> SinkNode {
        SinkNode {
            index,
            name: name.into(),
            groups,
            smart_filter,
        }
    }
    fn stream(sink: u32, groups: Vec<Group>) -> StreamNode {
        StreamNode { sink, groups }
    }
    fn listed(g: &Graph, default: &str) -> Vec<String> {
        g.sinks
            .iter()
            .filter(|s| g.offered(s, Some(default)))
            .map(|s| s.name.clone())
            .collect()
    }

    /// A laptop with a speaker equaliser and a Bluetooth equaliser.
    fn with_filters() -> Graph {
        Graph {
            sinks: vec![
                sink(1, "speakers", vec![], false),
                sink(2, "buds", vec![], false),
                sink(3, "eq.speakers", link("a"), true),
                sink(4, "eq.buds", link("b"), true),
            ],
            playing: vec![stream(1, link("a")), stream(2, link("b"))],
            recording: vec![],
        }
    }

    #[test]
    fn smart_filters_are_not_offered() {
        assert_eq!(listed(&with_filters(), "speakers"), ["speakers", "buds"]);
    }

    #[test]
    fn streams_may_land_on_the_filter_of_their_own_device_only() {
        let g = with_filters();
        assert!(g.is_placed("buds", "buds"));
        assert!(g.is_placed("buds", "eq.buds"));
        assert!(!g.is_placed("buds", "speakers"));
        assert!(!g.is_placed("buds", "eq.speakers"));
        assert!(!g.is_placed("gone", "speakers"));
    }

    #[test]
    fn outputs_that_feed_the_source_or_are_fed_by_it_are_left_out() {
        // "effect" plays into "speakers" through a second effect
        let g = Graph {
            sinks: vec![
                sink(1, "speakers", vec![], false),
                sink(2, "effect", link("a"), false),
                sink(3, "effect2", vec![Group::Module(7)], false),
                sink(4, "tv", vec![], false),
            ],
            playing: vec![stream(3, link("a")), stream(1, vec![Group::Module(7)])],
            recording: vec![],
        };
        assert_eq!(listed(&g, "speakers"), ["speakers", "tv"]);
        assert_eq!(listed(&g, "effect"), ["effect", "tv"]);
        assert_eq!(listed(&g, "tv"), ["speakers", "effect", "effect2", "tv"]);
    }

    #[test]
    fn loopbacks_count_as_connections() {
        let g = Graph {
            sinks: vec![sink(1, "speakers", vec![], false), sink(2, "null", vec![], false)],
            playing: vec![stream(1, vec![Group::Module(9)])],
            recording: vec![stream(2, vec![Group::Module(9)])],
        };
        assert_eq!(listed(&g, "speakers"), ["speakers"]);
    }

    #[test]
    fn a_loop_in_the_graph_does_not_hang() {
        let g = Graph {
            sinks: vec![sink(1, "a", link("x"), false), sink(2, "b", link("y"), false)],
            playing: vec![stream(2, link("x")), stream(1, link("y"))],
            recording: vec![],
        };
        assert_eq!(g.reachable(1), HashSet::from([2]));
    }
}
