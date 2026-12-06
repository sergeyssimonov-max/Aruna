import { commands, events } from '../bindings'
import type { ReaderApi } from './types'

async function unwrap<T>(
  response: Promise<{ status: 'ok'; data: T } | { status: 'error'; error: string }>,
): Promise<T> {
  const result = await response
  if (result.status === 'error') throw new Error(result.error)
  return result.data
}

export const readerApi: ReaderApi = {
  menu: (handle) => events.readerAction.listen(({ payload }) => handle(payload)),
  tree: (pkg) => unwrap(commands.corpusTree(pkg)),
  fragment: (pkg, { cth, id }) => unwrap(commands.corpusFragment(pkg, cth, id)),
  async savePdf(pkg, { cth, id }) {
    await unwrap(commands.savePdf(pkg, cth, id))
  },
}
