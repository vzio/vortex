//! The kinds of diagrams: what the first line of a source says it is.

pub mod class;
pub mod er;
pub mod flowchart;
pub mod gantt;
pub mod gitgraph;
pub mod journey;
pub mod mindmap;
pub mod pie;
pub mod requirement;
pub mod sequence;
pub mod state;
pub mod timeline;

use crate::source::Source;
use crate::{Drawing, Error, Options};

pub fn draw(source: &Source, options: &Options) -> Result<Drawing, Error> {
    let draw = match source.kind.as_str() {
        "graph" | "flowchart" | "flowchart-elk" => flowchart::draw,
        "sequenceDiagram" => sequence::draw,
        "stateDiagram" | "stateDiagram-v2" => state::draw,
        "classDiagram" | "classDiagram-v2" => class::draw,
        "erDiagram" => er::draw,
        "gantt" => gantt::draw,
        "pie" => pie::draw,
        "mindmap" => mindmap::draw,
        "timeline" => timeline::draw,
        "journey" => journey::draw,
        "gitGraph" => gitgraph::draw,
        "requirement" | "requirementDiagram" => requirement::draw,
        kind => {
            let name = match kind.trim_end_matches("-beta") {
                "block" => "block diagrams",
                "architecture" => "architecture diagrams",
                "packet" => "packet diagrams",
                "sankey" => "sankey diagrams",
                "quadrantChart" => "quadrant charts",
                "xychart" => "XY charts",
                "C4Context" | "C4Container" | "C4Component" | "C4Dynamic" | "C4Deployment" => {
                    "C4 diagrams"
                }
                "zenuml" => "ZenUML diagrams",
                "radar" => "radar charts",
                "treemap" => "treemaps",
                "kanban" => "kanban boards",
                "venn" => "Venn diagrams",
                _ => {
                    let kind: String = kind.chars().take(24).collect();
                    return Err(Error::at(
                        source.first,
                        format!("unknown kind of diagram `{kind}`"),
                    ));
                }
            };
            return Err(Error::at(source.first, format!("{name} aren't drawn")));
        }
    };
    draw(source, options)
}
