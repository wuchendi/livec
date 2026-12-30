import { ImageIcon } from 'lucide-react'
import type { ReactNode } from 'react'
import { useEffect, useId, useRef, useState } from 'react'
import { SelectField } from '@/shared/components/field'
import { Button } from '@/shared/components/ui/button'
import { Checkbox } from '@/shared/components/ui/checkbox'
import { Label } from '@/shared/components/ui/label'
import { Slider } from '@/shared/components/ui/slider'
import type { PictureSettings, Settings, SoundSettings } from './settings'
import { toBackground } from './storage'

const FILTER_LABELS: Record<PictureSettings['filter'], string> = {
  none: '原色',
  warm: '暖阳',
  cool: '清冷',
  film: '胶片',
  vivid: '鲜艳',
  mono: '黑白',
}
const BACKGROUND_LABELS: Record<PictureSettings['background'], string> = {
  none: '不处理',
  blur: '虚化',
  gradient: '渐变',
  image: '我的图片',
}

interface Props {
  settings: Settings
  onChange: (settings: Settings) => void
  /** A shared screen has no camera. */
  hasPicture?: boolean
  hasSound?: boolean
}

export function EffectsPanel({
  settings,
  onChange,
  hasPicture = true,
  hasSound = true,
}: Props) {
  const id = useId()
  const { picture, sound } = settings
  const changePicture = (change: Partial<PictureSettings>) =>
    onChange({ ...settings, picture: { ...picture, ...change } })
  const changeSound = (change: Partial<SoundSettings>) =>
    onChange({ ...settings, sound: { ...sound, ...change } })
  return (
    <div className="space-y-6">
      {hasPicture && (
        <>
          <Group title="美颜">
            <Amount
              label="磨皮"
              value={picture.smooth}
              onChange={(smooth) => changePicture({ smooth })}
            />
            <Amount
              label="提亮"
              value={picture.brighten}
              onChange={(brighten) => changePicture({ brighten })}
            />
          </Group>
          <Group title="滤镜">
            <SelectField
              id={`${id}-filter`}
              label="风格"
              options={FILTER_LABELS}
              value={picture.filter}
              onChange={(filter) => changePicture({ filter })}
              isDisabled={false}
            />
            {picture.filter !== 'none' && (
              <Amount
                label="强度"
                value={picture.strength}
                onChange={(strength) => changePicture({ strength })}
              />
            )}
          </Group>
          <Group title="背景">
            <SelectField
              id={`${id}-background`}
              label="模式"
              options={BACKGROUND_LABELS}
              value={picture.background}
              onChange={(background) => changePicture({ background })}
              isDisabled={false}
            />
            {picture.background === 'blur' && (
              <Amount
                label="程度"
                value={picture.blur}
                onChange={(blur) => changePicture({ blur })}
              />
            )}
            {picture.background === 'image' && (
              <ImageChoice
                hasImage={picture.image !== undefined}
                onChange={(image) => changePicture({ image })}
              />
            )}
          </Group>
        </>
      )}
      {hasSound && (
        <Group title="声音">
          <Label>
            <Checkbox
              checked={sound.denoise}
              onCheckedChange={(denoise) => changeSound({ denoise })}
            />
            降噪
          </Label>
          <Label>
            <Checkbox
              checked={sound.enhance}
              onCheckedChange={(enhance) => changeSound({ enhance })}
            />
            人声增强
          </Label>
          <Amount
            label="音量"
            max={2}
            value={sound.volume}
            onChange={(volume) => changeSound({ volume })}
          />
        </Group>
      )}
    </div>
  )
}

const Group = ({ title, children }: { title: string; children: ReactNode }) => (
  <fieldset className="min-w-0 space-y-4">
    <legend className="mb-3 text-sm font-semibold">{title}</legend>
    {children}
  </fieldset>
)

interface AmountProps {
  label: string
  value: number
  max?: number
  onChange: (value: number) => void
}

function Amount({ label, value, max = 1, onChange }: AmountProps) {
  const id = useId()
  const percent = Math.round(value * 100)
  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between text-sm">
        <span id={id} className="leading-none font-medium">
          {label}
        </span>
        <span aria-hidden className="text-muted-foreground tabular-nums">
          {percent}%
        </span>
      </div>
      <Slider
        aria-labelledby={id}
        format={{ style: 'unit', unit: 'percent' }}
        value={[percent]}
        max={max * 100}
        step={5}
        onValueChange={(value) => onChange([value].flat()[0]! / 100)}
      />
    </div>
  )
}

interface ImageChoiceProps {
  hasImage: boolean
  onChange: (image: Blob) => void
}

function ImageChoice({ hasImage, onChange }: ImageChoiceProps) {
  const [isPending, setIsPending] = useState(false)
  const [error, setError] = useState('')
  const input = useRef<HTMLInputElement>(null)
  // Other settings may change while the picture is prepared
  const latest = useRef(onChange)
  useEffect(() => {
    latest.current = onChange
  })

  async function choose(file: File) {
    setError('')
    setIsPending(true)
    try {
      const image = await toBackground(file)
      latest.current(image)
    } catch (error) {
      setError((error as Error).message)
    }
    setIsPending(false)
  }

  return (
    <div className="space-y-2">
      <input
        ref={input}
        type="file"
        accept="image/*"
        aria-label="背景图片"
        hidden
        onChange={({ currentTarget }) => {
          const file = currentTarget.files?.[0]
          // The same file can be chosen again
          currentTarget.value = ''
          if (file) void choose(file)
        }}
      />
      <Button
        type="button"
        variant="outline"
        disabled={isPending}
        onClick={() => input.current?.click()}
      >
        <ImageIcon />
        {hasImage ? '更换图片' : '选择图片'}
      </Button>
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
    </div>
  )
}
