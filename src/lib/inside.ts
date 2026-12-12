// Show inside (`decisions/2026/10/05/checked-folders-on-any-drive.md`): a Section can show inside
// another, whose Works and files then list as one, under its name. The setting is kept in
// settings.json as a map from a Section's id to the id of the one it shows inside (`ui.merge`).
// This is the one place that reads it: every other file asks these functions.
import type { Section } from './model'

/** Show inside, by Section id: the id of the Section each one shows inside. */
export type Inside = Record<string, string>
type Sections = readonly Pick<Section, 'id'>[]

/** Whether `id`'s own setting names another Section in the catalog, applied or not. */
const names = (sections: Sections, inside: Inside, id: string) => {
  const to = inside[id]
  return !!to && to !== id && sections.some(s => s.id === to)
}

/** The id of the Section that `id` shows inside, '' when it shows on its own. A setting naming a
 * Section not in the catalog, itself, or one whose own setting names another Section in the
 * catalog (applied or not) is ignored: no Section is two steps inside another. */
export function insideOf(sections: Sections, inside: Inside, id: string): string {
  return names(sections, inside, id) && !names(sections, inside, inside[id]) ? inside[id] : ''
}

/** The shown Section of `id`: the one it shows inside, or its own id. */
export const shownIdOf = (sections: Sections, inside: Inside, id: string) => insideOf(sections, inside, id) || id

/** Shown Section `id` and the Sections shown inside it, its own first, then in the catalog's order.
 * None when `id` itself shows inside another. */
export function partsOf<S extends Pick<Section, 'id'>>(sections: readonly S[], inside: Inside, id: string): S[] {
  if (insideOf(sections, inside, id)) return []
  const own = sections.filter(s => s.id === id)
  return [...own, ...sections.filter(s => s.id !== id && insideOf(sections, inside, s.id) === id)]
}

/** Whether other Sections show inside `id`: such a Section stays its own. */
export const holdsOthers = (sections: Sections, inside: Inside, id: string) => partsOf(sections, inside, id).length > 1

/** The Sections `s` can show inside (`decisions/2026/10/14/a-folder-takes-its-own-kind-or-becomes-a-section.md`):
 * any other whose own setting names no Section, so the choice is applied, but not one it was
 * split out of, at any depth, where its folder is. */
export function placesFor<S extends Pick<Section, 'id' | 'split_from'>>(sections: readonly S[], inside: Inside, s: S): S[] {
  const from = new Set<string>()
  for (let f = sections.find(t => t.id === s.split_from); f && !from.has(f.id); f = sections.find(t => t.id === f!.split_from)) from.add(f.id)
  return sections.filter(t => t.id !== s.id && !names(sections, inside, t.id) && !from.has(t.id))
}
