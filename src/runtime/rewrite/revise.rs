//! What a rewrite does to the projections, as upstream's in-memory platform
//! takes a rewrite's revisions into each key's input log (InMemory.ts
//! `reviseIntake`, Kernel.ts `projectionRewrites`): an event a key was given
//! and that changed, or that it is no longer given, goes to the `rewrite`
//! handler as a new row of the key's log, one input per route it had or has;
//! an event newly given to a key goes to `project`, an ordinary input, late.

use crate::dynamic::Name;
use crate::runtime::{Delivery, DeliveryId, Inner, Logged, Revision, RouteChange, Setup};
use std::collections::HashMap;
use std::rc::Rc;

/// A projection input a replay would hand over: the projection, its source,
/// the key and route, and the delivery.
pub(super) type Candidate = (usize, usize, String, Option<Name>, Delivery);

/// One delivery to one key of a projection: the projection's and its
/// source's places, the key, and the delivery's id.
type Given = (usize, usize, String, Rc<DeliveryId>);

/// What a key was given, or would be given now, of one delivery: the routes
/// it takes and the delivery.
struct Routed {
    routes: Vec<Option<Name>>,
    delivery: Delivery,
}

/// What a key was given of one delivery: where it is in the log of inputs
/// and its position in the key's input log, with its routes.
struct Was {
    at: usize,
    position: u64,
    routed: Routed,
}

/// What a projection is handed for one delivery to one key once a rewrite
/// is taken.
enum Follow {
    /// Changed, or no longer given (none now): a row of the key's log for
    /// `rewrite`.
    Rewrite(Routed, Option<Routed>),
    /// Newly given to the key: an ordinary input, for `project`.
    Project(Vec<Option<Name>>, Delivery),
}

impl Inner {
    /// Compare what each projection was given with what a replay would give
    /// it, and hand each key what changed, in the order the key was given it
    /// (an event newly given to a key after the rest).
    pub(super) fn revise(&mut self, setup: &Setup, candidates: Vec<Candidate>) {
        let old = std::mem::take(&mut self.inputs);
        let mut given: HashMap<Given, Was> = HashMap::new();
        for (at, logged) in old.iter().enumerate() {
            let id = (logged.projection, logged.source, logged.key.clone());
            let was = given
                .entry((id.0, id.1, id.2, logged.delivery.id.clone()))
                .or_insert_with(|| Was {
                    at,
                    position: logged.position,
                    routed: Routed {
                        routes: Vec::new(),
                        delivery: logged.delivery.clone(),
                    },
                });
            was.routed.routes.push(logged.route.clone());
        }
        let mut kept: Vec<Vec<Logged>> = vec![Vec::new(); old.len()];
        let mut follows: Vec<(usize, usize, String, u64, Follow)> = Vec::new();
        for ((p, s, key, id), now) in by_delivery(candidates) {
            let Some(was) = given.remove(&(p, s, key.clone(), id)) else {
                follows.push((
                    p,
                    s,
                    key,
                    u64::MAX,
                    Follow::Project(now.routes, now.delivery),
                ));
                continue;
            };
            kept[was.at] = (now.routes.iter())
                .map(|route| Logged {
                    projection: p,
                    source: s,
                    key: key.clone(),
                    route: route.clone(),
                    position: was.position,
                    delivery: now.delivery.clone(),
                })
                .collect();
            if changed(&was.routed, &now) {
                follows.push((
                    p,
                    s,
                    key,
                    was.position,
                    Follow::Rewrite(was.routed, Some(now)),
                ));
            }
        }
        for ((p, s, key, _), was) in given {
            follows.push((p, s, key, was.position, Follow::Rewrite(was.routed, None)));
        }
        self.inputs = kept.into_iter().flatten().collect();
        follows.sort_by(|first, second| {
            (first.0, &first.2, first.3).cmp(&(second.0, &second.2, second.3))
        });
        for (p, s, key, _, follow) in follows {
            match follow {
                Follow::Rewrite(was, now) => {
                    let position = self.next_position(p, &key);
                    self.follow(setup, p, s, &revised(key, position, was, now));
                }
                Follow::Project(routes, delivery) => {
                    self.hand_over(setup, p, s, &delivery, &key, routes);
                }
            }
        }
    }
}

/// What a replay gives each key, by delivery, in the order it gives it.
fn by_delivery(candidates: Vec<Candidate>) -> Vec<(Given, Routed)> {
    let mut grouped: Vec<(Given, Routed)> = Vec::new();
    let mut index: HashMap<Given, usize> = HashMap::new();
    for (p, s, key, route, delivery) in candidates {
        let id = (p, s, key, delivery.id.clone());
        if let Some(&at) = index.get(&id) {
            grouped[at].1.routes.push(route);
            continue;
        }
        index.insert(id.clone(), grouped.len());
        let routes = vec![route];
        grouped.push((id, Routed { routes, delivery }));
    }
    grouped
}

/// Whether a key's input changed: its event, its source's state, or the
/// routes it takes.
fn changed(was: &Routed, now: &Routed) -> bool {
    was.delivery.event != now.delivery.event
        || was.delivery.state != now.delivery.state
        || was.routes.len() != now.routes.len()
        || now.routes.iter().any(|route| !was.routes.contains(route))
}

/// The row a key's `rewrite` handler is handed: one input per route the
/// key had or has, the ones it had first (Kernel.ts `projectionRewrites`),
/// at `position` in the key's input log.
fn revised(key: String, position: u64, was: Routed, now: Option<Routed>) -> Revision {
    let is: &[Option<Name>] = now.as_ref().map_or(&[], |now| &now.routes);
    let mut routes: Vec<RouteChange> = (was.routes.iter())
        .map(|route| {
            if is.contains(route) {
                RouteChange::Kept(route.clone())
            } else {
                RouteChange::Removed(route.clone())
            }
        })
        .collect();
    let added = is.iter().filter(|route| !was.routes.contains(route));
    routes.extend(added.map(|route| RouteChange::Added(route.clone())));
    Revision {
        key,
        position,
        routes,
        before: was.delivery,
        after: now.map(|now| now.delivery),
    }
}
