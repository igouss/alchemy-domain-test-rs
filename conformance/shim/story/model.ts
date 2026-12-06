/** What one Story.make reads of the upstream model, once. */
interface Removed {
  readonly name: string;
  readonly why: string;
}

/**
 * Everything one Story.make translates once: which blocks the port can run, the
 * codecs, and where each event and command belongs.
 */
export const analyse = (domain: any) => {
  const defs = domain.definitions;
  const removed: Array<Removed> = [];
  const aggregates: ReadonlyArray<any> = defs.aggregates;
  const aggByName = new Map<string, any>(aggregates.map((a: any) => [a.aggregateName, a]));
  const commandClass = new Map<string, { cls: any; aggregate: any }>();
  for (const a of aggregates) for (const c of a.definition.commands) commandClass.set(c.tag, { cls: c, aggregate: a });
  // A decision's command is decided by the decision: it has no aggregate of its own.
  const decisions: ReadonlyArray<any> = defs.decisions ?? [];
  for (const d of decisions) commandClass.set(d.command.tag, { cls: d.command, aggregate: undefined });
  const eventClass = new Map<string, any>();
  for (const a of aggregates) for (const e of a.definition.events) eventClass.set(e.tag, e);
  // The events views declare they emit (an undeclared view emits the events it folds).
  for (const v of defs.views as ReadonlyArray<any>) for (const e of v.definition.events ?? []) eventClass.set(e.tag, e);
  // The events streams' entries may be.
  for (const s of defs.streams ?? []) for (const e of s.definition.entries ?? []) eventClass.set(e.tag, e);
  const viewByName = new Map<string, any>((defs.views as ReadonlyArray<any>).map((v: any) => [v.viewName, v]));

  // What the port lacks: a view of a source outside the model, and the policies and
  // projections on such a view. A model with any of them is refused (see make).
  const outside = (view: any) =>
    view.definition.from.some((s: any) => (s.kind === "View" ? !viewByName.has(s.viewName) : !aggByName.has(s.aggregateName)));
  const lacking = new Set<string>();
  for (const view of defs.views as ReadonlyArray<any>) {
    if (!outside(view)) continue;
    lacking.add(view.viewName);
    removed.push({ name: "view " + view.viewName, why: "a view of a source outside the model" });
  }
  const onLacking = (from: ReadonlyArray<any>) => from.some((s: any) => s.kind === "View" && lacking.has(s.viewName));
  for (const policy of defs.policies as ReadonlyArray<any>) {
    if (onLacking([policy.definition.from].flat())) removed.push({ name: "policy " + policy.policyName, why: "a policy on a view the port lacks" });
  }
  for (const projection of defs.projections ?? []) {
    if (onLacking(projection.definition.from)) removed.push({ name: "projection " + projection.projectionName, why: "a projection on a view the port lacks" });
  }
  return { aggregates, aggByName, viewByName, commandClass, decisions, eventClass, views: defs.views as ReadonlyArray<any>, policies: defs.policies as ReadonlyArray<any>, projections: (defs.projections ?? []) as ReadonlyArray<any>, streams: (defs.streams ?? []) as ReadonlyArray<any>, queries: (defs.queries ?? []) as ReadonlyArray<any>, removed, sagas: domain.sagas ?? [], rewrites: (defs.rewrites ?? []) as ReadonlyArray<any>, compactions: (defs.compactions ?? []) as ReadonlyArray<any> };
};

export type Model = ReturnType<typeof analyse>;
