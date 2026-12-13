// A window's catalog store and its rune mirror: the window reads `held`, and every change goes
// through `store` (`store.ts`), which tells the mirror. The catalog and the Marks are raw: a
// change is a new object, never an edit in place, as a deep proxy per Work held the page for
// seconds on a large Section. Thumbnails are added in place as batches arrive.
import { api } from './api'
import type { Catalog, Marks, Thumb } from './model'
import { noMarks } from './progress'
import { CatalogStore } from './store'

class Held {
  catalog = $state.raw<Catalog>({ v: 1, sections: [] })
  marks = $state.raw<Marks>(noMarks())
  thumbs = $state<Record<string, Thumb>>({})
  thumbsLeft = $state(0)
}

export const store = new CatalogStore(api)
export const held = new Held()
store.onchange = c => {
  if (c.what === 'catalog') held.catalog = store.catalog
  else if (c.what === 'marks') held.marks = store.marks
  else {
    if (c.added) for (const x of c.added) held.thumbs[x.id] = x
    else held.thumbs = { ...store.thumbs }
    held.thumbsLeft = store.thumbsLeft
  }
}
