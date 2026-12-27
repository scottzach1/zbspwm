//! What `bspc query` answers, and the report for bars.

use serde_json::{Value, json};

use crate::{
    Desktop, DesktopId, Flag, Kind, Layout, Mode, Monitor, MonitorId, NodeId, Place, Placement,
    Query, State, Target,
};

impl State {
    /// Where the selectors of a query start.
    fn origin(&self, from: &Target) -> Result<(MonitorId, DesktopId, Place), String> {
        let (mut monitor, mut desktop) = (self.focused_monitor, self.shown());
        let mut place = self.here();
        match from {
            Target::Monitor(Some(s)) => monitor = self.find_monitor(s, monitor)?,
            Target::Desktop(Some(s)) => desktop = self.find_desktop(s, desktop)?,
            Target::Node(Some(s)) => place = self.select(s, place).ok_or_else(String::new)?,
            _ => {}
        }
        Ok((monitor, desktop, place))
    }

    /// The monitors that a query is about.
    pub(crate) fn query_monitors(&self, query: &Query) -> Result<Vec<MonitorId>, String> {
        let (from, ..) = self.origin(&query.from)?;
        let target = match &query.target {
            Target::Everything => None,
            Target::Monitor(None) => Some(from),
            Target::Monitor(Some(selector)) => Some(self.find_monitor(selector, from)?),
            Target::Desktop(_) | Target::Node(_) => {
                let (desktops, _) = self.query(query)?;
                desktops.first().map(|&id| self.desktop(id).monitor)
            }
        };
        let filter = query.monitors.as_ref();
        let mut ids: Vec<_> = self.monitors.iter().map(|monitor| monitor.id).collect();
        ids.retain(|&id| {
            target.is_none_or(|target| id == target)
                && filter.is_none_or(|filter| self.monitor_matches(id, filter))
        });
        Ok(ids)
    }

    /// The desktops that a query is about, and the node if it is about one.
    pub(crate) fn query(&self, query: &Query) -> Result<(Vec<DesktopId>, Option<NodeId>), String> {
        let (near, from, here) = self.origin(&query.from)?;
        let mut monitor = None;
        let (target, node) = match &query.target {
            Target::Everything => (None, None),
            Target::Monitor(selector) => {
                let find = |s| self.find_monitor(s, near);
                monitor = Some(selector.as_ref().map_or(Ok(near), find)?);
                (None, None)
            }
            Target::Desktop(None) => (Some(from), None),
            Target::Desktop(Some(selector)) => (Some(self.find_desktop(selector, from)?), None),
            Target::Node(selector) => {
                let place = selector
                    .as_ref()
                    .map_or(Some(here), |s| self.select(s, here));
                let place = place.ok_or_else(String::new)?;
                let node = place.node.ok_or_else(String::new)?;
                (Some(place.desktop), Some(node))
            }
        };
        let filter = query.desktops.as_ref();
        let on = query.monitors.as_ref();
        let desktops = self.desktops.iter().filter(|desktop| {
            target.is_none_or(|target| desktop.id == target)
                && monitor.is_none_or(|monitor| desktop.monitor == monitor)
                && on.is_none_or(|filter| self.monitor_matches(desktop.monitor, filter))
                && filter.is_none_or(|filter| self.desktop_matches(desktop.id, from, filter))
        });
        Ok((desktops.map(|desktop| desktop.id).collect(), node))
    }

    pub(crate) fn query_nodes(&self, query: &Query) -> Result<Vec<NodeId>, String> {
        let (desktops, target) = self.query(query)?;
        let (.., here) = self.origin(&query.from)?;
        let mut ids = Vec::new();
        for desktop in desktops {
            ids.extend(self.tree.on_desktop(desktop).into_iter().filter(|&id| {
                let node = Some(id);
                let place = Place { desktop, node };
                let fits = |filter| self.matches(place, here, filter);
                target.is_none_or(|target| id == target) && query.nodes.as_ref().is_none_or(fits)
            }));
        }
        Ok(ids)
    }

    /// One line about the monitors, their desktops and focused nodes, for bars, as
    /// from `bspc subscribe report`.
    pub fn report(&self) -> String {
        let monitors = self.monitors.iter();
        let monitors: Vec<_> = monitors.map(|monitor| self.report_on(monitor)).collect();
        format!("{}{}\n", self.config.status_prefix, monitors.join(":"))
    }

    fn report_on(&self, monitor: &Monitor) -> String {
        let is_focused = monitor.id == self.focused_monitor;
        let mut report = String::from(if is_focused { "M" } else { "m" });
        report += &monitor.name;
        for desktop in self.desktops.iter().filter(|d| d.monitor == monitor.id) {
            let status = match (self.tree.root(desktop.id), desktop.id == monitor.shown) {
                (Some(_), true) => 'O',
                (Some(_), false) => 'o',
                (None, true) => 'F',
                (None, false) => 'f',
            };
            report += &format!(":{status}{}", desktop.name);
        }
        let shown = self.desktop(monitor.shown);
        report += match shown.layout {
            Layout::Tiled => ":LT",
            Layout::Monocle => ":LM",
        };
        if let Some(node) = shown.focus.and_then(|id| self.tree.get(id)) {
            report += match (&node.kind, node.shape.mode) {
                (Kind::Split { .. } | Kind::Receptacle, _) => ":T@:G",
                (_, Mode::Tiled) => ":TT:G",
                (_, Mode::PseudoTiled) => ":TP:G",
                (_, Mode::Floating) => ":TF:G",
                (_, Mode::Fullscreen) => ":T=:G",
            };
            let flags = [
                (node.flags.sticky, 'S'),
                (node.flags.private, 'P'),
                (node.flags.locked, 'L'),
                (node.flags.marked, 'M'),
            ];
            report.extend(flags.iter().filter(|(set, _)| *set).map(|(_, flag)| flag));
        }
        report
    }

    /// The first monitor, desktop or node that `bspc query -T` is about.
    pub(crate) fn describe_target(&self, target: Target) -> Result<Value, String> {
        let is_monitor = matches!(target, Target::Everything | Target::Monitor(_));
        let query = Query::about(target);
        let (desktops, node) = self.query(&query)?;
        Ok(match (node, desktops.as_slice()) {
            (Some(id), _) => self.describe(id),
            (None, [id]) if !is_monitor => self.describe_desktop(self.desktop(*id)),
            _ => {
                let monitors = self.query_monitors(&query)?;
                let id = monitors.first().ok_or_else(String::new)?;
                self.describe_monitor(self.monitor(*id))
            }
        })
    }

    /// A monitor in the shape of `bspc query -T -m`.
    pub(crate) fn describe_monitor(&self, monitor: &Monitor) -> Value {
        let area = monitor.area;
        // As in bspwm, that of bars counts too.
        let free = monitor.padding.inside(monitor.free_area);
        let desktops = self.desktops.iter().filter(|d| d.monitor == monitor.id);
        json!({
            "name": monitor.name,
            "id": monitor.id,
            "windowGap": monitor.window_gap,
            "borderWidth": monitor.border_width.unwrap_or(self.config.border_width),
            "focusedDesktopId": monitor.shown,
            "rectangle": area,
            "padding": {
                "top": free.y - area.y,
                "right": area.x + area.width - free.x - free.width,
                "bottom": area.y + area.height - free.y - free.height,
                "left": free.x - area.x,
            },
            "desktops": desktops.map(|d| self.describe_desktop(d)).collect::<Value>(),
        })
    }

    /// A desktop in the shape of `bspc query -T -d`.
    pub(crate) fn describe_desktop(&self, desktop: &Desktop) -> Value {
        let root = self.tree().root(desktop.id);
        json!({
            "name": desktop.name,
            "id": desktop.id,
            "layout": desktop.layout,
            "userLayout": desktop.chosen_layout(),
            "windowGap": desktop.window_gap,
            "borderWidth": desktop.border_width.unwrap_or(self.config.border_width),
            "padding": desktop.padding,
            "focusedNodeId": desktop.focus.map_or(0, |id| id.0),
            "root": root.map(|id| self.describe(id)),
        })
    }

    /// Every window on screen that has a size, from the bottom to the top.
    pub(crate) fn describe_placements(&self) -> Value {
        let mut placements = self.placements();
        placements.retain(|placement| placement.content.width > 0 && placement.content.height > 0);
        let describe = |placement: Placement| {
            let window = match self.tree.get(placement.node).map(|node| &node.kind) {
                Some(Kind::Leaf(window)) => window,
                _ => return None,
            };
            Some(json!({
                "id": placement.node.0,
                "identifier": window.identifier,
                "className": window.app_id,
                "rectangle": placement.content,
                "borderWidth": placement.border,
            }))
        };
        placements.into_iter().filter_map(describe).collect()
    }

    /// A node in the shape of `bspc query -T -n`.
    pub(crate) fn describe(&self, id: NodeId) -> Value {
        let Some(node) = self.tree.get(id) else {
            return Value::Null;
        };
        let mut value = json!({
            "id": id.0,
            "rectangle": node.rect,
            "marked": node.flags.marked,
            "locked": node.flags.locked,
            "private": node.flags.private,
            "hidden": self.tree.has_flag(id, Flag::Hidden),
            "sticky": node.flags.sticky,
            "vacant": self.tree.is_vacant(id),
            "presel": node.presel.map(|presel| json!({
                "splitDir": presel.dir,
                "splitRatio": presel.ratio,
            })),
            "client": null,
            "firstChild": null,
            "secondChild": null,
        });
        match &node.kind {
            Kind::Receptacle => {}
            Kind::Leaf(window) => {
                value["client"] = json!({
                    "className": window.app_id,
                    "instanceName": window.app_id,
                    "title": window.title,
                    "identifier": window.identifier,
                    "state": node.shape.mode,
                    "lastState": node.shape.last,
                    "layer": node.shape.layer,
                    "lastLayer": node.shape.last_layer,
                    "borderWidth": node.shape.border.unwrap_or(self.config.border_width),
                    "floatingRectangle": node.shape.floating,
                });
            }
            Kind::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                value["splitType"] = json!(axis);
                value["splitRatio"] = json!(ratio);
                if node.flags.tabbed {
                    value["tabbed"] = json!(true);
                }
                value["firstChild"] = self.describe(*first);
                value["secondChild"] = self.describe(*second);
            }
        }
        value
    }
}
