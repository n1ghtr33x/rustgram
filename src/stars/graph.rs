//! The charts of what was earned: LoadCharts of info_channel_earn_list.cpp

use super::{Amount, GEM, STAR, earn::Earn, sheet::Page};
use crate::{
    groups::chart::{self, ABOVE, BELOW, HEIGHT, Kind, View},
    kit::{
        emoji,
        lang::t,
        theme::c,
    },
    ui::Rustgram,
};
use gpui::{AnyElement, Context, FontWeight, MouseMoveEvent, canvas, div, prelude::*, px};
use std::{cell::Cell, rc::Rc};
use tdlib_rs::enums::StatisticalGraph;

/// infoLayerWidth without what is around a chart
const INNER: f32 = 364. - 2. * 22.;

#[derive(Clone)]
pub struct Graph {
    view: View,
    /// Which money it is about, or none for the hours of the views
    sign: &'static str,
    /// Where it begins in the window
    left: Rc<Cell<f32>>,
}

impl Graph {
    pub fn new(title: &'static str, sign: &'static str, found: &StatisticalGraph) -> Option<Self> {
        let StatisticalGraph::Data(data) = found else { return None };
        let kind = if sign.is_empty() { Kind::Lines } else { Kind::Bars };
        let mut view = chart::read(title, kind, &data.json_data, String::new())?;
        // ponytail: the whole time at once, without the bar that chooses a part of it
        view.range = (0., 1.);
        Some(Self { view, sign, left: Rc::default() })
    }

    /// What a point says: Toncoins come in billionths.
    fn words(&self, at: usize) -> String {
        let number = |value: f64| match self.sign {
            GEM => format!("{GEM} {}", Amount::nanos(value as i64).text()),
            STAR => format!("{STAR} {}", Amount::whole(value as i64).text()),
            _ => chart::spaced(value),
        };
        let numbers: Vec<_> = self.view.numbers(at).into_iter().map(|(.., value)| number(value)).collect();
        format!("{} \u{2022} {}", self.view.chart.moment(at), numbers.join(", "))
    }
}

impl Rustgram {
    pub fn earn_charts(&self, serial: u64, earn: &Earn, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let one = |(at, graph): (usize, &Graph)| {
            let (view, left) = (graph.view.clone(), graph.left.clone());
            let under = match view.picked {
                Some(point) => graph.words(point),
                None => view.chart.dates(0, view.chart.times.len() - 1),
            };
            let moved = cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let Some(Page::Earn(earn)) = this.star_bill(serial).map(|bill| &mut bill.page) else { return };
                let Some(graph) = earn.graphs.get_mut(at) else { return };
                let point = graph.view.nearest((event.position.x.as_f32() - graph.left.get()) / INNER);
                if graph.view.picked.replace(point) != Some(point) {
                    cx.notify();
                }
            });
            let look = view.look();
            let title = t(view.chart.title);
            div()
                .px(px(22.))
                .pt(px(12.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().h(px(20.)).truncate().text_color(c("windowSubTextFg")).child(emoji::text(&under)))
                .child(
                    div().id(("star-graph", at)).w(px(INNER)).h(px(HEIGHT - ABOVE - BELOW)).on_mouse_move(moved).child(
                        canvas(
                            move |bounds, _, _| left.set(bounds.left().as_f32()),
                            move |bounds, _, window, _| view.paint(look, bounds, false, window),
                        )
                        .size_full(),
                    ),
                )
                .into_any_element()
        };
        earn.graphs.iter().enumerate().map(one).collect()
    }
}
