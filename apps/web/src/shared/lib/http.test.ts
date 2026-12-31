import { expect, it, vi } from 'vitest'
import { http } from './http'

it('sends files as they are and other bodies as JSON', async () => {
  const sent: RequestInit[] = []
  vi.stubGlobal('fetch', async (_: string, init: RequestInit) => {
    sent.push(init)
    return new Response(null, { status: 204 })
  })
  const picture = new Blob(['x'], { type: 'image/jpeg' })
  await http('PUT', '/a', picture)
  await http('PUT', '/a', { b: 1 })
  expect(sent[0]!.body).toBe(picture)
  expect(sent[0]!.headers).toBeUndefined()
  expect(sent[1]!.body).toBe('{"b":1}')
  expect(sent[1]!.headers).toEqual({ 'Content-Type': 'application/json' })
})
