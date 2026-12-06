//! The MIDI graph's rows, names and connect actions (a slice of [`TuiApp`]).

use super::*;

impl TuiApp {
    // ---- MIDI graph --------------------------------------------------------------

    /// The graph's draw rows from the last tick's endpoint/link snapshot.
    pub fn graph_rows(&self) -> Vec<GraphRow> {
        graph_rows(&self.endpoints, &self.links)
    }

    /// An endpoint's name ("gone" if it disappeared since the snapshot).
    pub fn graph_source_name(&self, port: &Port) -> String {
        self.endpoints
            .iter()
            .find(|endpoint| &endpoint.port == port)
            .map_or_else(|| "gone".to_string(), |endpoint| endpoint.label.clone())
    }

    /// The recognised keyboard model behind a live-device endpoint.
    pub fn graph_source_kind(&self, port: &Port) -> Option<&'static str> {
        let Port::Device(name) = port else {
            return None;
        };
        self.devices
            .iter()
            .find(|device| &device.name == name)
            .and_then(|device| device.identity.as_deref())
            .and_then(device_type)
    }

    /// The endpoint label, with the model when it is recognised.
    pub fn graph_source_label(&self, port: &Port) -> String {
        let label = self.graph_source_name(port);
        self.graph_source_kind(port)
            .map_or(label.clone(), |kind| format!("{label} ({kind})"))
    }

    /// The sinks a source could still feed: every sink endpoint it has no link to.
    pub fn graph_sinks(&self, source: &Port) -> Vec<(Port, String)> {
        self.endpoints
            .iter()
            .filter(|endpoint| {
                endpoint.sink
                    && &endpoint.port != source
                    && !self
                        .links
                        .iter()
                        .any(|(from, sink)| from == source && sink == &endpoint.port)
            })
            .map(|endpoint| (endpoint.port.clone(), endpoint.label.clone()))
            .collect()
    }

    /// Move the graph highlight (negative up).
    pub fn graph_move(&mut self, delta: isize) {
        let len = self.graph_rows().len();
        if len == 0 {
            self.graph_sel = 0;
            return;
        }
        self.graph_sel = self
            .graph_sel
            .saturating_add_signed(delta)
            .min(len - 1);
    }

    /// Do what a graph row offers: a link unroutes, a connect row opens the sink
    /// picker, a source row just selects.
    pub fn graph_activate(&mut self, index: usize) {
        self.graph_sel = index;
        match self.graph_rows().get(index).cloned() {
            Some(GraphRow::Link(source, sink)) => self.routing.disconnect(source, sink),
            Some(GraphRow::Source(source)) => {
                self.popup = Some(Popup::GraphSinks(source, 0));
            }
            None => {}
        }
    }

    /// Connect the open graph popup's highlighted sink to its source.
    pub fn confirm_graph_sink(&mut self, row: usize) {
        let Some(Popup::GraphSinks(source, _)) = self.popup.clone() else {
            return;
        };
        if let Some((sink, _)) = self.graph_sinks(&source).get(row).cloned() {
            self.routing.connect(source, sink);
        }
        self.popup = None;
    }

}
