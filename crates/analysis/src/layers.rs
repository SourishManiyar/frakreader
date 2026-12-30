//! Puts the boxes of a graph into layers, so that arrows lead down from one to the next. Plain
//! geometry: it knows nothing of papers and windows.
//!
//! 1. Arrows that would close a circle are turned round for the time being.
//! 2. Each box stands as many layers below the top as the longest way to it has arrows.
//! 3. An arrow over several layers gets a place of its own in each of them, so it leads around
//!    the boxes there.
//! 4. A few passes move boxes near their neighbours, to have fewer crossings.
//! 5. Each layer is moved sideways as close to its neighbours as its order allows.
//!
//! Between two layers there is nothing but arrows, and in a layer an arrow has its own place. So
//! no arrow can touch a box to which it does not belong. The same graph always gives the same
//! picture: nothing here depends on the order of a hash map or on chance.

use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
}

/// What stands where. All of it is right of and below 0, 0.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layers {
    /// The upper left corner of each box.
    pub boxes: Vec<Spot>,
    /// The way of each arrow, from the box it leaves to the one it leads to. Empty for an arrow from
    /// a box to itself, and for one that is there already.
    pub lines: Vec<Vec<Spot>>,
    /// The layer of each box and where its middle is, and the same for each arrow on its way.
    pub places: Vec<Was>,
    pub ways: Vec<Vec<Was>>,
    pub width: f32,
    pub height: f32,
}

/// A place in the picture before: a layer, counted from the top, and how far to the right.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Was {
    pub layer: usize,
    pub x: f32,
}

/// Where things were in a picture that has changed a little, by their numbers in the new one. What is
/// there stays where it was, as far as there is room and arrows still lead down.
#[derive(Clone, Debug, Default)]
pub struct Before {
    pub boxes: Vec<Option<Was>>,
    pub arrows: Vec<Vec<Was>>,
}

/// The space between two boxes beside each other, between an arrow and what is beside it, and
/// between two layers.
const BESIDE: f32 = 16.0;
const LINE: f32 = 12.0;
const BELOW: f32 = 34.0;
/// Two layers are further apart where arrows lead far to the side, up to this.
const FAR_BELOW: f32 = 84.0;
/// The space between two arrows at the edge of a box, if there is room.
const PORT: f32 = 12.0;
/// So many beginnings and passes to have fewer crossings, and so many to move the layers.
const BEGINNINGS: usize = 4;
const PASSES: usize = 12;
const MOVES: usize = 24;
/// How much more it matters that something stays where it was than that an arrow is straight.
const STAYS: f32 = 50.0;
/// So many straight parts make a curve.
const PARTS: usize = 14;

/// A box, or the place of an arrow in a layer that it passes.
struct Node {
    width: f32,
    layer: usize,
    /// In the layers next to it, and how much it matters that the way there is straight.
    above: Vec<(usize, f32)>,
    below: Vec<(usize, f32)>,
}

/// Whether arrows have to be turned round, so that none leads back to where it came from.
fn turned(count: usize, arrows: &[(usize, usize)]) -> Vec<bool> {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (number, (from, _)) in arrows.iter().enumerate() {
        out[*from].push(number);
    }
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        New,
        Open,
        Done,
    }
    let mut state = vec![State::New; count];
    let mut turned = vec![false; arrows.len()];
    // Boxes to which nothing leads come first, else a circle may be cut above one of them.
    let mut led_to = vec![false; count];
    arrows.iter().for_each(|(_, to)| led_to[*to] = true);
    let first = (0..count).filter(|of| !led_to[*of] || *of == 0);
    for start in first.chain(0..count) {
        if state[start] != State::New {
            continue;
        }
        // Without recursion, as a chain may be long.
        let mut open = vec![(start, 0)];
        state[start] = State::Open;
        while let Some((of, next)) = open.last_mut() {
            let Some(arrow) = out[*of].get(*next) else {
                state[*of] = State::Done;
                open.pop();
                continue;
            };
            *next += 1;
            let to = arrows[*arrow].1;
            match state[to] {
                State::Open => turned[*arrow] = true,
                State::New => {
                    state[to] = State::Open;
                    open.push((to, 0));
                }
                State::Done => {}
            }
        }
    }
    turned
}

/// How many arrows are on the longest way to each box, or the layer it had if that is lower. No circle
/// may be there.
fn depths(count: usize, arrows: &[(usize, usize)], before: &Before) -> Vec<usize> {
    let mut left = vec![0_usize; count];
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (from, to) in arrows {
        left[*to] += 1;
        out[*from].push(*to);
    }
    // A layer that makes no sense would make as many empty ones.
    let was = |of: usize| {
        before
            .boxes
            .get(of)
            .copied()
            .flatten()
            .map_or(0, |was| was.layer)
    };
    let mut depth: Vec<usize> = (0..count).map(|of| was(of).min(4 * count)).collect();
    let mut ready: Vec<usize> = (0..count).filter(|of| left[*of] == 0).collect();
    while let Some(of) = ready.pop() {
        for to in &out[of] {
            depth[*to] = depth[*to].max(depth[of] + 1);
            left[*to] -= 1;
            if left[*to] == 0 {
                ready.push(*to);
            }
        }
    }
    depth
}

/// How many pairs of ways between a layer and the next one cross.
fn crossings(layer: &[usize], nodes: &[Node], place: &[usize], below: usize) -> usize {
    // How many ways lead to each place so far, as sums over parts that can be added up fast.
    let mut sums = vec![0_usize; below + 1];
    let (mut found, mut all) = (0, 0);
    let mut ends = Vec::new();
    for of in layer {
        ends.clear();
        ends.extend(nodes[*of].below.iter().map(|(to, _)| place[*to]));
        for end in &ends {
            let mut at = end + 1;
            let mut before = 0;
            while at > 0 {
                before += sums[at];
                at &= at - 1;
            }
            found += all - before;
        }
        for end in &ends {
            let mut at = end + 1;
            while at <= below {
                sums[at] += 1;
                at += at.isolate_lowest_one();
            }
            all += 1;
        }
    }
    found
}

/// How often the ways to these places cross if the first ones begin on the left, and if they begin
/// on the right. Both lists are in order.
fn crossed(left: &[usize], right: &[usize]) -> (usize, usize) {
    let (mut own, mut other) = (0, 0);
    let (mut under, mut up_to) = (0, 0);
    for end in left {
        while under < right.len() && right[under] < *end {
            under += 1;
        }
        while up_to < right.len() && right[up_to] <= *end {
            up_to += 1;
        }
        own += under;
        other += right.len() - up_to;
    }
    (own, other)
}

struct Order {
    layers: Vec<Vec<usize>>,
    /// Where each node is in its layer.
    place: Vec<usize>,
}

impl Order {
    fn note(&mut self, layer: usize) {
        for (place, of) in self.layers[layer].iter().enumerate() {
            self.place[*of] = place;
        }
    }

    fn crossings(&self, nodes: &[Node]) -> usize {
        let pairs = self.layers.windows(2);
        pairs
            .map(|pair| crossings(&pair[0], nodes, &self.place, pair[1].len()))
            .sum()
    }

    /// Orders a layer by where the neighbours in one of the others are, in the middle.
    fn sort(&mut self, layer: usize, nodes: &[Node], by_above: bool) {
        let middle = |of: &usize| -> f32 {
            let near = if by_above {
                &nodes[*of].above
            } else {
                &nodes[*of].below
            };
            if near.is_empty() {
                // It stays where it is.
                return self.place[*of] as f32;
            }
            let sum: usize = near.iter().map(|(to, _)| self.place[*to]).sum();
            sum as f32 / near.len() as f32
        };
        let mut sorted: Vec<(f32, usize)> = self.layers[layer]
            .iter()
            .map(|of| (middle(of), *of))
            .collect();
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.layers[layer] = sorted.into_iter().map(|(_, of)| of).collect();
        self.note(layer);
    }

    /// Exchanges two beside each other where that gives fewer crossings. Says whether it did.
    fn exchange(&mut self, nodes: &[Node]) -> bool {
        let mut better = false;
        for layer in 0..self.layers.len() {
            let ends = |of: usize, above: bool| {
                let near = if above {
                    &nodes[of].above
                } else {
                    &nodes[of].below
                };
                let mut ends: Vec<usize> = near.iter().map(|(to, _)| self.place[*to]).collect();
                ends.sort_unstable();
                ends
            };
            let own = self.layers[layer].iter();
            let mut ends: Vec<[Vec<usize>; 2]> =
                own.map(|of| [ends(*of, true), ends(*of, false)]).collect();
            for at in 1..self.layers[layer].len() {
                let (left, right) = (&ends[at - 1], &ends[at]);
                let above = crossed(&left[0], &right[0]);
                let below = crossed(&left[1], &right[1]);
                if above.1 + below.1 < above.0 + below.0 {
                    self.layers[layer].swap(at - 1, at);
                    ends.swap(at - 1, at);
                    better = true;
                }
            }
            self.note(layer);
        }
        better
    }

    /// Tries several beginnings, as each of them may end where no small step makes it better.
    fn untangle(&mut self, nodes: &[Node]) {
        let first = self.layers.clone();
        let mut best = (self.crossings(nodes), first.clone());
        for beginning in 0..BEGINNINGS {
            self.layers.clone_from(&first);
            if beginning & 2 != 0 {
                self.layers.iter_mut().for_each(|layer| layer.reverse());
            }
            (0..self.layers.len()).for_each(|layer| self.note(layer));
            self.improve(nodes, beginning & 1, &mut best);
        }
        self.layers = best.1;
        (0..self.layers.len()).for_each(|layer| self.note(layer));
    }

    /// Goes down and up through the layers, beginning with one of them, and keeps the best order.
    fn improve(&mut self, nodes: &[Node], upwards: usize, best: &mut (usize, Vec<Vec<usize>>)) {
        for pass in 0..PASSES {
            if best.0 == 0 {
                break;
            }
            let last = self.layers.len();
            if pass % 2 == upwards {
                (1..last).for_each(|layer| self.sort(layer, nodes, true));
            } else {
                (0..last - 1)
                    .rev()
                    .for_each(|layer| self.sort(layer, nodes, false));
            }
            for _ in 0..4 {
                if !self.exchange(nodes) {
                    break;
                }
            }
            let now = self.crossings(nodes);
            if now < best.0 {
                *best = (now, self.layers.clone());
            }
        }
    }
}

/// Moves a row of things as close as it can be to where each of them wants to be, without
/// changing their order. `apart` is the space needed between the middles of one and the next.
fn settle(wanted: &[(f32, f32)], apart: &[f32]) -> Vec<f32> {
    // Without the space they need, the places only have to go up. Where they would go down, those
    // beside each other share one.
    let mut shift = 0.0;
    let mut groups: Vec<(f32, f32, usize)> = Vec::new();
    for (at, (want, weight)) in wanted.iter().enumerate() {
        if at > 0 {
            shift += apart[at - 1];
        }
        let mut group = ((want - shift) * weight, *weight, 1);
        while let Some(last) = groups.last()
            && last.0 / last.1 > group.0 / group.1
        {
            group = (last.0 + group.0, last.1 + group.1, last.2 + group.2);
            groups.pop();
        }
        groups.push(group);
    }
    let mut found = Vec::with_capacity(wanted.len());
    let mut shift = 0.0;
    for (sum, weight, count) in groups {
        for _ in 0..count {
            if !found.is_empty() {
                shift += apart[found.len() - 1];
            }
            found.push(sum / weight + shift);
        }
    }
    found
}

/// The space needed between the middles of two nodes beside each other.
fn apart(a: &Node, b: &Node) -> f32 {
    let line = |node: &Node| node.width == 0.0;
    let space = if line(a) || line(b) { LINE } else { BESIDE };
    (a.width + b.width) / 2.0 + space
}

/// Where the middle of each node is, from left to right.
/// Those with a place in `was` stay there if they can.
fn across(order: &Order, nodes: &[Node], was: &[Option<f32>]) -> Vec<f32> {
    let mut x = vec![0.0_f32; nodes.len()];
    let gaps: Vec<Vec<f32>> = order
        .layers
        .iter()
        .map(|layer| {
            let pairs = layer.windows(2);
            pairs
                .map(|pair| apart(&nodes[pair[0]], &nodes[pair[1]]))
                .collect()
        })
        .collect();
    for (layer, gaps) in order.layers.iter().zip(&gaps) {
        let whole: f32 = gaps.iter().sum();
        let mut at = -whole / 2.0;
        for (number, of) in layer.iter().enumerate() {
            x[*of] = at;
            at += gaps.get(number).copied().unwrap_or_default();
        }
    }
    x.iter_mut()
        .zip(was)
        .for_each(|(x, was)| *x = was.unwrap_or(*x));
    let count = order.layers.len();
    for pass in 0..MOVES {
        // At first only by the layer before, then by both.
        let both = pass >= MOVES / 2;
        for step in 0..count {
            let down = pass % 2 == 0;
            let layer = if down { step } else { count - 1 - step };
            let own = &order.layers[layer];
            let wanted: Vec<(f32, f32)> = own
                .iter()
                .map(|of| {
                    let node = &nodes[*of];
                    if let Some(was) = was[*of] {
                        return (was, STAYS);
                    }
                    let above = node.above.iter().filter(|_| both || down);
                    let below = node.below.iter().filter(|_| both || !down);
                    let near = above.chain(below);
                    let (sum, weight) = near.fold((0.0, 0.0), |(sum, all), (to, weight)| {
                        (sum + x[*to] * weight, all + weight)
                    });
                    if weight > 0.0 {
                        (sum / weight, weight)
                    } else {
                        (x[*of], 0.1)
                    }
                })
                .collect();
            for (of, new) in own.iter().zip(settle(&wanted, &gaps[layer])) {
                x[*of] = new;
            }
        }
    }
    x
}

/// Places at the edge of a box for arrows that go to these places or come from there, by number.
fn ports(middle: f32, width: f32, mut ends: Vec<(f32, usize)>, put: &mut [f32]) {
    ends.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let count = ends.len() as f32;
    let step = PORT.min(0.8 * width / count.max(1.0));
    for (at, (_, number)) in ends.into_iter().enumerate() {
        put[number] = middle + (at as f32 - (count - 1.0) / 2.0) * step;
    }
}

/// Goes on from the last spot of a line to this one, in a curve that begins and ends upright.
fn curve(line: &mut Vec<Spot>, to: Spot) {
    let Some(from) = line.last().copied() else {
        line.push(to);
        return;
    };
    let parts = if (from.x - to.x).abs() < 0.5 || (from.y - to.y).abs() < 0.5 {
        1
    } else {
        PARTS
    };
    for part in 1..=parts {
        // Closer to each other at both ends, where it bends most.
        let t = part as f32 / parts as f32;
        let t = 0.4 * t + 0.6 * t * t * (3.0 - 2.0 * t);
        // A curve of Bézier whose handles are upright, in the middle of the height.
        let aside = t * t * (3.0 - 2.0 * t);
        let down = 1.5 * t * (1.0 - t) + t * t * t;
        line.push(Spot {
            x: from.x + (to.x - from.x) * aside,
            y: from.y + (to.y - from.y) * down,
        });
    }
}

/// Places boxes of these sizes and the arrows between them. The first box is at the top if nothing
/// leads to it, or if it is in a circle.
///
/// Arrows with a number that no box has are left out.
pub fn place(boxes: &[(f32, f32)], arrows: &[(usize, usize)], before: &Before) -> Layers {
    let count = boxes.len();
    if count == 0 {
        return Layers {
            lines: vec![Vec::new(); arrows.len()],
            ..Layers::default()
        };
    }
    let size = |of: usize| {
        let (width, height) = boxes[of];
        let sane = |side: f32| if side.is_finite() { side.max(1.0) } else { 1.0 };
        (sane(width), sane(height))
    };
    // Each only once, and none to itself.
    let mut known: Vec<((usize, usize), usize)> = arrows
        .iter()
        .enumerate()
        .filter(|(_, (from, to))| from != to && *from < count && *to < count)
        .map(|(number, arrow)| (*arrow, number))
        .collect();
    known.sort_unstable();
    known.dedup_by_key(|(arrow, _)| *arrow);
    known.sort_unstable_by_key(|(_, number)| *number);
    let own: Vec<(usize, usize)> = known.iter().map(|(arrow, _)| *arrow).collect();
    let turned = turned(count, &own);
    let down = own.iter().zip(&turned);
    let down = down.map(|((from, to), turned)| if *turned { (*to, *from) } else { (*from, *to) });
    let down: Vec<(usize, usize)> = down.collect();
    let mut depth = depths(count, &down, before);
    // Without the layers in which nothing is left.
    let mut used = depth.clone();
    used.sort_unstable();
    used.dedup();
    let rank = |of: usize| used.partition_point(|own| *own < of);
    let before_rank = |was: &Was| Was {
        layer: rank(was.layer),
        ..*was
    };
    depth.iter_mut().for_each(|own| *own = rank(*own));

    let mut nodes: Vec<Node> = (0..count)
        .map(|of| Node {
            width: size(of).0,
            layer: depth[of],
            above: Vec::new(),
            below: Vec::new(),
        })
        .collect();
    // The nodes on the way of each arrow, from top to bottom.
    let mut ways: Vec<Vec<usize>> = Vec::with_capacity(down.len());
    for (from, to) in &down {
        let mut way = vec![*from];
        for layer in depth[*from] + 1..depth[*to] {
            way.push(nodes.len());
            nodes.push(Node {
                width: 0.0,
                layer,
                above: Vec::new(),
                below: Vec::new(),
            });
        }
        way.push(*to);
        for pair in way.windows(2) {
            let inner = |of: usize| of >= count;
            // Long arrows should be straight in the middle.
            let weight = match (inner(pair[0]), inner(pair[1])) {
                (true, true) => 8.0,
                (false, false) => 1.0,
                _ => 2.0,
            };
            nodes[pair[0]].below.push((pair[1], weight));
            nodes[pair[1]].above.push((pair[0], weight));
        }
        ways.push(way);
    }

    let last = nodes.iter().map(|node| node.layer).max().unwrap_or(0);
    let mut order = Order {
        layers: vec![Vec::new(); last + 1],
        place: vec![0; nodes.len()],
    };
    // From the top down in the order of the arrows, so that relatives begin beside each other.
    let mut seen = vec![false; nodes.len()];
    for start in (0..nodes.len()).filter(|of| nodes[*of].above.is_empty()) {
        let mut open = vec![start];
        while let Some(of) = open.pop() {
            if std::mem::replace(&mut seen[of], true) {
                continue;
            }
            order.layers[nodes[of].layer].push(of);
            open.extend(nodes[of].below.iter().rev().map(|(to, _)| *to));
        }
    }
    // What was there before keeps its place. What is new goes to its neighbours.
    let known_before = before.boxes.iter().take(count);
    let has_before = known_before.flatten().any(|was| was.x.is_finite());
    let mut x: Vec<Option<f32>> = vec![None; nodes.len()];
    if has_before {
        let sane = |was: &Was| Some(was.x).filter(|x| x.is_finite());
        for (own, was) in x.iter_mut().zip(before.boxes.iter().take(count)) {
            *own = was.as_ref().and_then(sane);
        }
        for ((way, (from, to)), (_, number)) in ways.iter().zip(&down).zip(&known) {
            let inner = way.iter().enumerate().skip(1).take(way.len() - 2);
            let was = before.arrows.get(*number).map_or(&[][..], Vec::as_slice);
            let was: Vec<Was> = was.iter().map(before_rank).collect();
            for (at, of) in inner {
                let same = was.iter().find(|was| was.layer == nodes[*of].layer);
                x[*of] = same.and_then(sane).or_else(|| {
                    let (a, b) = (x[*from]?, x[*to]?);
                    Some(a + (b - a) * at as f32 / (way.len() - 1) as f32)
                });
            }
        }
    }
    let was = x.clone();
    if has_before {
        for layer in &mut order.layers {
            let near = |of: usize| {
                let above = nodes[of].above.iter().filter_map(|(to, _)| x[*to]);
                let (sum, all) = above.fold((0.0, 0.0), |(sum, all), x| (sum + x, all + 1.0));
                (all > 0.0).then(|| sum / all)
            };
            let new = layer.iter().map(|of| (*of, x[*of].or_else(|| near(*of))));
            let mut new: Vec<(usize, Option<f32>)> = new.collect();
            new.iter().for_each(|(of, own)| x[*of] = *own);
            new.sort_by(|a, b| match (a.1, b.1) {
                (Some(a), Some(b)) => a.total_cmp(&b),
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (None, None) => Ordering::Equal,
            });
            *layer = new.into_iter().map(|(of, _)| of).collect();
        }
    }
    (0..=last).for_each(|layer| order.note(layer));
    if has_before {
        for _ in 0..4 {
            if !order.exchange(&nodes) {
                break;
            }
        }
    } else {
        order.untangle(&nodes);
    }

    let mut x = across(&order, &nodes, &was);
    let left = (0..nodes.len()).map(|of| x[of] - nodes[of].width / 2.0);
    let left = left.fold(f32::INFINITY, f32::min);
    x.iter_mut().for_each(|x| *x -= left);
    let width = (0..nodes.len()).map(|of| x[of] + nodes[of].width / 2.0);
    let width = width.fold(0.0, f32::max);

    // Where each arrow leaves a box and where it comes in, by its place on the way.
    let mut leaves = vec![0.0; ways.len()];
    let mut enters = vec![0.0; ways.len()];
    let mut below: Vec<Vec<(f32, usize)>> = vec![Vec::new(); count];
    let mut above: Vec<Vec<(f32, usize)>> = vec![Vec::new(); count];
    for (number, way) in ways.iter().enumerate() {
        below[way[0]].push((x[way[1]], number));
        above[way[way.len() - 1]].push((x[way[way.len() - 2]], number));
    }
    for of in 0..count {
        ports(
            x[of],
            nodes[of].width,
            std::mem::take(&mut below[of]),
            &mut leaves,
        );
        ports(
            x[of],
            nodes[of].width,
            std::mem::take(&mut above[of]),
            &mut enters,
        );
    }

    // From top to bottom.
    let spot_on = |number: usize, at: usize| {
        let way = &ways[number];
        match at {
            0 => leaves[number],
            at if at + 1 == way.len() => enters[number],
            at => x[way[at]],
        }
    };
    let mut tops = Vec::with_capacity(last + 1);
    let mut heights = vec![0.0_f32; last + 1];
    for (of, node) in nodes[..count].iter().enumerate() {
        heights[node.layer] = heights[node.layer].max(size(of).1);
    }
    let mut widest = vec![0.0_f32; last + 1];
    for (number, way) in ways.iter().enumerate() {
        for at in 1..way.len() {
            let to_the_side = (spot_on(number, at) - spot_on(number, at - 1)).abs();
            let layer = nodes[way[at - 1]].layer;
            widest[layer] = widest[layer].max(to_the_side);
        }
    }
    let mut y = 0.0;
    for layer in 0..=last {
        tops.push(y);
        y += heights[layer] + (BELOW + 0.08 * widest[layer]).min(FAR_BELOW);
    }
    let height = tops[last] + heights[last];

    let top_of = |of: usize| {
        let layer = nodes[of].layer;
        tops[layer] + (heights[layer] - size(of).1) / 2.0
    };
    let mut lines = vec![Vec::new(); arrows.len()];
    for (at, way) in ways.iter().enumerate() {
        let mut line = Vec::with_capacity(2 + PARTS * way.len());
        for (step, of) in way.iter().enumerate() {
            let layer = nodes[*of].layer;
            let x = spot_on(at, step);
            let (upper, lower) = (tops[layer], tops[layer] + heights[layer]);
            if step > 0 {
                curve(&mut line, Spot { x, y: upper });
            }
            // Through the layer, or only to the edge of the box.
            if step == 0 {
                let y = top_of(*of) + size(*of).1;
                line.push(Spot { x, y });
                if lower > y {
                    line.push(Spot { x, y: lower });
                }
            } else if step + 1 == way.len() {
                let y = top_of(*of);
                if y > upper {
                    line.push(Spot { x, y });
                }
            } else {
                line.push(Spot { x, y: lower });
            }
        }
        if turned[at] {
            line.reverse();
        }
        lines[known[at].1] = line;
    }
    let corner = |of: usize| Spot {
        x: x[of] - nodes[of].width / 2.0,
        y: top_of(of),
    };
    let place = |of: usize| Was {
        layer: nodes[of].layer,
        x: x[of],
    };
    let mut passed = vec![Vec::new(); arrows.len()];
    for (way, (_, number)) in ways.iter().zip(&known) {
        let inner = &way[1..way.len() - 1];
        passed[*number] = inner.iter().map(|of| place(*of)).collect();
    }
    Layers {
        places: (0..count).map(place).collect(),
        ways: passed,
        boxes: (0..count).map(corner).collect(),
        lines,
        width,
        height,
    }
}

/// The ways in which the keys move from one box to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

/// How far a spot is from the straight line between two others.
fn far(from: Spot, to: Spot, spot: Spot) -> f32 {
    let (x, y) = (to.x - from.x, to.y - from.y);
    let length = x * x + y * y;
    let along = if length > 0.0 {
        (((spot.x - from.x) * x + (spot.y - from.y) * y) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (from.x + along * x - spot.x).hypot(from.y + along * y - spot.y)
}

impl Layers {
    /// The box at a spot. Its sizes are those that were given to [`place`].
    pub fn box_at(&self, sizes: &[(f32, f32)], spot: Spot) -> Option<usize> {
        let mut all = self.boxes.iter().zip(sizes);
        all.position(|(corner, (width, height))| {
            (corner.x..=corner.x + width).contains(&spot.x)
                && (corner.y..=corner.y + height).contains(&spot.y)
        })
    }

    /// The arrow that is nearest to a spot, if it is no further away than this.
    pub fn arrow_at(&self, spot: Spot, reach: f32) -> Option<usize> {
        let mut best: Option<(f32, usize)> = None;
        for (number, line) in self.lines.iter().enumerate() {
            for part in line.windows(2) {
                let far = far(part[0], part[1], spot);
                if far <= reach && best.is_none_or(|(least, _)| far < least) {
                    best = Some((far, number));
                }
            }
        }
        best.map(|(_, number)| number)
    }

    /// The box to which a key leads from this one. Up and down follow an arrow if there is one, to
    /// the nearest layer, and there to the box that is least far to the side. Left and right stay in the layer.
    pub fn next(
        &self,
        sizes: &[(f32, f32)],
        arrows: &[(usize, usize)],
        from: usize,
        way: Way,
    ) -> Option<usize> {
        let middle = |of: usize| Spot {
            x: self.boxes[of].x + sizes[of].0 / 2.0,
            y: self.boxes[of].y + sizes[of].1 / 2.0,
        };
        if from >= self.boxes.len() {
            return None;
        }
        let own = middle(from);
        let others = (0..self.boxes.len()).filter(|of| *of != from);
        let least = |far: &dyn Fn(usize) -> f32, all: Vec<usize>| {
            all.into_iter().min_by(|a, b| far(*a).total_cmp(&far(*b)))
        };
        let aside = |of: usize| (middle(of).x - own.x).abs();
        if matches!(way, Way::Left | Way::Right) {
            let fits = |of: &usize| {
                let level = (middle(*of).y - own.y).abs() < 0.5;
                level && (middle(*of).x < own.x) == (way == Way::Left)
            };
            return least(&aside, others.filter(fits).collect());
        }
        let further = |of: &usize| {
            let by = middle(*of).y - own.y;
            if way == Way::Down {
                by > 0.5
            } else {
                by < -0.5
            }
        };
        let joined = arrows.iter().filter_map(|(a, b)| match from {
            of if of == *a => Some(*b),
            of if of == *b => Some(*a),
            _ => None,
        });
        let joined: Vec<usize> = joined.filter(further).collect();
        let near = |of: usize| 1e4 * (middle(of).y - own.y).abs() + aside(of);
        if joined.is_empty() {
            least(&near, others.filter(further).collect())
        } else {
            least(&near, joined)
        }
    }
}

/// What is wrong with a picture, to test and to measure it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Faults {
    /// Pairs of boxes that lie over each other.
    pub overlaps: usize,
    /// Arrows that touch a box to which they do not belong, once for each such box.
    pub through: usize,
}

pub fn faults(sizes: &[(f32, f32)], arrows: &[(usize, usize)], placed: &Layers) -> Faults {
    let corners = placed.boxes.iter().zip(sizes);
    let boxes: Vec<(Spot, Spot)> = corners
        .map(|(from, (width, height))| {
            let to = Spot {
                x: from.x + width,
                y: from.y + height,
            };
            (*from, to)
        })
        .collect();
    let mut found = Faults::default();
    for (at, a) in boxes.iter().enumerate() {
        let over =
            |b: &&(Spot, Spot)| a.0.x < b.1.x && b.0.x < a.1.x && a.0.y < b.1.y && b.0.y < a.1.y;
        found.overlaps += boxes[at + 1..].iter().filter(over).count();
    }
    for (line, (from, to)) in placed.lines.iter().zip(arrows) {
        for (number, own) in boxes.iter().enumerate() {
            if number != *from && number != *to {
                let mut parts = line.windows(2);
                found.through += usize::from(parts.any(|part| touches(part[0], part[1], own)));
            }
        }
    }
    found
}

/// How often two arrows cross.
pub fn all_crossings(placed: &Layers) -> usize {
    let mut found = 0;
    // A corner of a line that lies on the other one counts for only one of its parts.
    let side = |a: Spot, b: Spot, c: Spot| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let cross = |a: &[Spot], b: &[Spot]| {
        let (one, two) = (side(a[0], a[1], b[0]), side(a[0], a[1], b[1]));
        let (three, four) = (side(b[0], b[1], a[0]), side(b[0], b[1], a[1]));
        (one < 0.0) != (two < 0.0) && (three < 0.0) != (four < 0.0)
    };
    for (at, a) in placed.lines.iter().enumerate() {
        for b in &placed.lines[at + 1..] {
            for part in a.windows(2) {
                found += b.windows(2).filter(|other| cross(part, other)).count();
            }
        }
    }
    found
}

/// Whether a straight line has a part inside a box, by cutting off what is outside.
fn touches(from: Spot, to: Spot, area: &(Spot, Spot)) -> bool {
    let (mut first, mut last) = (0.0_f32, 1.0_f32);
    let sides = [
        (from.x, to.x - from.x, area.0.x, area.1.x),
        (from.y, to.y - from.y, area.0.y, area.1.y),
    ];
    for (start, along, low, high) in sides {
        // The edge itself is not inside.
        let (low, high) = (low + 0.01, high - 0.01);
        if along.abs() < 1e-6 {
            if start < low || start > high {
                return false;
            }
            continue;
        }
        let (a, b) = ((low - start) / along, (high - start) / along);
        first = first.max(a.min(b));
        last = last.min(a.max(b));
    }
    first < last
}

#[cfg(test)]
mod tests;
