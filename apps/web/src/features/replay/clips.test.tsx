import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, expect, it, vi } from 'vitest'
import { connections } from '@/features/player/connections'
import { queryClient } from '@/shared/lib/query-client'
import { open, ROOM, read, serve } from '@/test/app'
import type { Clip, MediaFile, Recording } from './api'

const STARTED = new Date(2026, 11, 30, 20, 15).getTime()
const clip = (id: string, name: string, more: Partial<Clip> = {}): Clip => ({
  id,
  name,
  start_ms: 0,
  duration_ms: 65_000,
  url: `/clip/${id}/1/s/index.m3u8`,
  state: 'ready',
  ...more,
})
const UNFINISHED = { duration_ms: null, url: null }

let recording: Recording
let file: MediaFile
/** Answer to a change or a request for a file; the default is success. */
let refusal: [number, { error: string }] | undefined
let changes: [string, unknown][]
let saved: { href: string | null; name: string }[]
let play: ReturnType<typeof vi.spyOn>

beforeEach(() => {
  recording = {
    id: 'a',
    started_ms: STARTED,
    duration_ms: 3_599_600,
    url: '/replay/a/1/s/index.m3u8',
    clips: [clip('c1', '开场')],
  }
  file = { state: 'none' }
  refusal = undefined
  changes = []
  saved = []
  vi.restoreAllMocks()
  play = vi
    .spyOn(connections, 'hls')
    .mockResolvedValue({ show: () => {} }) as typeof play
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
    saved.push({ href: this.getAttribute('href'), name: this.download })
  })
})

function visit(path: string, canManage = true) {
  const requests = serve((request, body) => {
    if (!request.startsWith('GET')) {
      changes.push([request, body])
      if (refusal) return refusal
      if (request.endsWith('/file')) return [200, file]
      return request.startsWith('POST') ? [201, { id: 'new' }] : [204]
    }
    if (request.endsWith('/file')) return [200, file]
    if (request.endsWith('/recordings')) return [200, [recording]]
    return read(request, {
      ...ROOM,
      status: 'ended',
      end_reason: 'stopped',
      can_manage: canManage,
    })
  })
  open(path)
  return requests
}
const REPLAY = '/rooms/r1/replays/a'
const reread = (key: string) =>
  act(() => queryClient.invalidateQueries({ queryKey: [key] }))

it('lists clips below their replay on the room page', async () => {
  visit('/rooms/r1', false)
  const list = await screen.findByRole('list', { name: '片段' })
  await userEvent.click(within(list).getByRole('link', { name: '开场 1:05' }))
  expect(
    await screen.findByRole('heading', { name: '晚间节目 · 片段' }),
  ).toBeDefined()
})

it('lets a viewer play a clip at its own address, and nothing more', async () => {
  const requests = visit('/rooms/r1/clips/c1', false)
  expect(await screen.findByLabelText('回放画面')).toBeDefined()
  await waitFor(() => expect(play).toHaveBeenCalled())
  expect(play.mock.calls[0]![0]).toBe('/clip/c1/1/s/index.m3u8')
  expect(screen.getByRole('heading', { name: '开场' })).toBeDefined()
  expect(screen.queryByRole('button', { name: /下载|删除|重命名/ })).toBeNull()
  await userEvent.click(screen.getByRole('link', { name: '看完整回放' }))
  expect(await screen.findByRole('link', { name: '开场 1:05' })).toBeDefined()
  expect(
    screen.queryByRole('button', { name: /下载|删除|重命名|剪辑/ }),
  ).toBeNull()
  expect(requests.some((request) => request.endsWith('/file'))).toBe(false)
})

it('cuts a clip from the position of the player, corrected by typing', async () => {
  visit(REPLAY)
  const video = (await screen.findByLabelText('回放画面')) as HTMLVideoElement
  const user = userEvent.setup()
  expect(screen.getByText(/相差约 2 秒/)).toBeDefined()
  video.currentTime = 65
  await user.click(screen.getByRole('button', { name: '用当前位置作为开始' }))
  const [start, end] = [
    screen.getByLabelText<HTMLInputElement>('开始'),
    screen.getByLabelText<HTMLInputElement>('结束'),
  ]
  expect(start.value).toBe('1:05')
  await user.clear(start)
  await user.type(start, '1：00')
  await user.type(screen.getByLabelText('片段名称'), ' 高潮 ')
  // Nothing is sent before the times can be read
  await user.type(end, 'soon')
  await user.click(screen.getByRole('button', { name: '剪辑' }))
  expect(changes).toEqual([])
  await user.clear(end)
  // The last second of the replay is not complete
  await user.type(end, '1:00:00')
  await user.click(screen.getByRole('button', { name: '剪辑' }))
  await waitFor(() => expect(start.value).toBe(''))
  expect(changes).toEqual([
    [
      'POST /api/rooms/r1/recordings/a/clips',
      { name: '高潮', start_ms: 60_000, end_ms: 3_599_600 },
    ],
  ])
})

it('keeps the form when the service refuses the clip', async () => {
  visit(REPLAY)
  refusal = [400, { error: 'clip_too_short' }]
  await userEvent.type(await screen.findByLabelText('开始'), '0:01')
  await userEvent.type(screen.getByLabelText('结束'), '0:02')
  await userEvent.type(screen.getByLabelText('片段名称'), 'x')
  await userEvent.click(screen.getByRole('button', { name: '剪辑' }))
  expect(await screen.findByText('片段至少要有 2 秒')).toBeDefined()
  expect(screen.getByLabelText<HTMLInputElement>('开始').value).toBe('0:01')
})

it('follows clips that are made or failed', async () => {
  recording.clips = [
    clip('c1', '开场', { ...UNFINISHED, state: 'preparing' }),
    clip('c2', '结尾', { ...UNFINISHED, state: 'failed' }),
  ]
  visit(REPLAY)
  expect(await screen.findByText('正在生成…')).toBeDefined()
  expect(screen.getByText('生成失败')).toBeDefined()
  expect(screen.getByText(/请删除后重新剪辑/)).toBeDefined()
  expect(screen.queryByRole('button', { name: /^下载 开场/ })).toBeNull()
  recording = { ...recording, clips: [clip('c1', '开场')] }
  expect(
    await screen.findByRole('link', { name: '开场 1:05' }, { timeout: 4000 }),
  ).toBeDefined()
})

it('renames and deletes a clip, which needs a confirmation', async () => {
  visit(REPLAY)
  const user = userEvent.setup()
  await user.click(await screen.findByRole('button', { name: '重命名 开场' }))
  const name = within(screen.getByRole('dialog')).getByLabelText('片段名称')
  await user.clear(name)
  await user.type(name, '片头{Enter}')
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  await user.click(screen.getByRole('button', { name: '删除 开场' }))
  expect(changes).toHaveLength(1)
  await user.click(
    within(screen.getByRole('alertdialog')).getByRole('button', {
      name: '删除',
    }),
  )
  await waitFor(() =>
    expect(changes).toEqual([
      ['PATCH /api/rooms/r1/clips/c1', { name: '片头' }],
      ['DELETE /api/rooms/r1/clips/c1', undefined],
    ]),
  )
})

it('prepares an MP4 file and downloads it once', async () => {
  visit(REPLAY)
  const button = await screen.findByRole('button', { name: '下载 MP4' })
  file = { state: 'preparing' }
  await userEvent.click(button)
  expect(await screen.findByText(/需要几分钟/)).toBeDefined()
  expect(button.getAttribute('aria-disabled')).toBe('true')
  expect(saved).toEqual([])
  file = { state: 'ready', url: '/download/a.mp4', bytes: 1 }
  const expected = {
    href: '/download/a.mp4',
    name: '晚间节目 2026-12-30 20-15.mp4',
  }
  await waitFor(() => expect(saved).toEqual([expected]), { timeout: 4000 })
  await reread('file')
  expect(saved).toHaveLength(1)
  // It is there now
  await userEvent.click(button)
  await waitFor(() => expect(saved).toEqual([expected, expected]))
  expect(changes.map(([request]) => request)).toEqual([
    'POST /api/rooms/r1/recordings/a/file',
    'POST /api/rooms/r1/recordings/a/file',
  ])
})

it('goes on with a file that is prepared when the page opens', async () => {
  file = { state: 'preparing' }
  visit('/rooms/r1/clips/c1')
  expect(await screen.findByText(/需要几分钟/)).toBeDefined()
  file = { state: 'ready', url: '/download/c1.mp4', bytes: 1 }
  await reread('file')
  await waitFor(() =>
    expect(saved).toEqual([
      { href: '/download/c1.mp4', name: '开场 2026-12-30 20-15.mp4' },
    ]),
  )
})

it('does not download a file that was ready before', async () => {
  file = { state: 'ready', url: '/download/a.mp4', bytes: 1 }
  visit(REPLAY)
  await screen.findByRole('button', { name: '下载 MP4' })
  await waitFor(() =>
    expect(queryClient.getQueryData(['file', 'a'])).toEqual(file),
  )
  expect(saved).toEqual([])
})

it('gives the reason of a failed file and asks again', async () => {
  recording.clips = []
  file = { state: 'failed', code: 'disk_full' }
  visit(REPLAY)
  expect(
    await screen.findByText(/准备失败：服务器的磁盘空间不够/),
  ).toBeDefined()
  file = { state: 'preparing' }
  await userEvent.click(screen.getByRole('button', { name: '下载 MP4' }))
  expect(await screen.findByText(/需要几分钟/)).toBeDefined()
  expect(screen.queryByText(/准备失败/)).toBeNull()
})

it('says when the preparation was cut off', async () => {
  file = { state: 'preparing' }
  visit(REPLAY)
  await screen.findByText(/需要几分钟/)
  file = { state: 'none' }
  await reread('file')
  expect(await screen.findByText(/准备被中断/)).toBeDefined()
})

it('says when a clip was deleted, also while it plays', async () => {
  visit('/rooms/r1/clips/c1', false)
  await waitFor(() => expect(play).toHaveBeenCalled())
  recording = { ...recording, clips: [] }
  act(() => play.mock.calls[0]![2]())
  expect(await screen.findByText('片段不存在或已删除')).toBeDefined()
})

it('loads a clip again whose address ran out', async () => {
  visit('/rooms/r1/clips/c1', false)
  await waitFor(() => expect(play).toHaveBeenCalled())
  act(() => play.mock.calls[0]![2]())
  expect(await screen.findByText('片段加载失败')).toBeDefined()
  recording = { ...recording, clips: [clip('c1', '开场', { url: '/clip/2' })] }
  fireEvent.click(screen.getByRole('button', { name: '重试' }))
  await waitFor(() => expect(play.mock.lastCall![0]).toBe('/clip/2'))
})
