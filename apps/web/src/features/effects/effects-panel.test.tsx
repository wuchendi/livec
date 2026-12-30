import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { beforeEach, expect, it, vi } from 'vitest'
import { EffectsPanel } from './effects-panel'
import type { Settings } from './settings'
import { DEFAULTS } from './settings'
import { toBackground } from './storage'

vi.mock('./storage')

const user = userEvent.setup()
const IMAGE = new Blob()
let settings: Settings

beforeEach(() => {
  vi.mocked(toBackground).mockReset()
})

interface PageProps {
  initial: Settings
  hasPicture?: boolean
  hasSound?: boolean
}

function Page({ initial, ...parts }: PageProps) {
  const [value, setValue] = useState(initial)
  const change = (next: Settings) => {
    settings = next
    setValue(next)
  }
  return <EffectsPanel settings={value} onChange={change} {...parts} />
}

function show(
  picture: Partial<Settings['picture']> = {},
  parts: Omit<PageProps, 'initial'> = {},
) {
  settings = { ...DEFAULTS, picture: { ...DEFAULTS.picture, ...picture } }
  render(<Page initial={settings} {...parts} />)
}

// Without a layout the sliders stay invisible, so they have no role
const findSlider = (name: string) =>
  screen.queryByLabelText(name, { selector: 'input' })
const slider = (name: string) => findSlider(name)!

async function select(label: string, option: string) {
  await user.click(screen.getByRole('combobox', { name: label }))
  await user.click(await screen.findByRole('option', { name: option }))
}

it('changes amounts with the keyboard', () => {
  show()
  fireEvent.keyDown(slider('磨皮'), { key: 'ArrowRight' })
  expect(settings.picture.smooth).toBe(0.05)
  expect(slider('磨皮').getAttribute('aria-valuetext')).toBe('5%')
  fireEvent.keyDown(slider('音量'), { key: 'End' })
  expect(settings.sound.volume).toBe(2)
})

it('shows the strength only with a filter', async () => {
  show()
  expect(findSlider('强度')).toBeNull()
  await select('风格', '胶片')
  expect(settings.picture.filter).toBe('film')
  expect(findSlider('强度')).not.toBeNull()
})

it('shows the amount only with a blurred background', async () => {
  show()
  expect(findSlider('程度')).toBeNull()
  await select('模式', '虚化')
  expect(settings.picture.background).toBe('blur')
  expect(findSlider('程度')).not.toBeNull()
})

it('changes the sound', async () => {
  show()
  await user.click(screen.getByRole('checkbox', { name: '降噪' }))
  await user.click(screen.getByRole('checkbox', { name: '人声增强' }))
  expect(settings.sound).toEqual({ denoise: false, enhance: true, volume: 1 })
})

it('hides what the caller has no device for', () => {
  show({}, { hasPicture: false })
  for (const name of ['美颜', '滤镜', '背景'])
    expect(screen.queryByRole('group', { name })).toBeNull()
  expect(screen.getByRole('group', { name: '声音' })).toBeDefined()
})

it('hides the sound', () => {
  show({}, { hasSound: false })
  expect(screen.queryByRole('group', { name: '声音' })).toBeNull()
  expect(screen.getByRole('group', { name: '美颜' })).toBeDefined()
})

it('takes the picture of the user and keeps changes made meanwhile', async () => {
  let finish = (_: Blob) => {}
  vi.mocked(toBackground).mockReturnValue(
    new Promise((resolve) => (finish = resolve)),
  )
  show({ background: 'image' })
  const file = new File(['x'], 'a.png', { type: 'image/png' })
  await user.upload(screen.getByLabelText('背景图片'), file)
  expect(toBackground).toHaveBeenCalledWith(file)
  fireEvent.keyDown(slider('提亮'), { key: 'End' })
  finish(IMAGE)
  await screen.findByRole('button', { name: '更换图片' })
  expect(settings.picture).toMatchObject({ image: IMAGE, brighten: 1 })
})

it('says why a file is refused', async () => {
  vi.mocked(toBackground).mockRejectedValue(new Error('打不开这个文件'))
  show({ background: 'image' })
  await user.upload(
    screen.getByLabelText('背景图片'),
    new File(['x'], 'a.png', { type: 'image/png' }),
  )
  expect((await screen.findByRole('alert')).textContent).toBe('打不开这个文件')
  await waitFor(() =>
    expect(
      screen.getByRole('button', { name: '选择图片' }).hasAttribute('disabled'),
    ).toBe(false),
  )
})
