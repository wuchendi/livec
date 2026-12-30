import { ChevronDownIcon } from 'lucide-react'
import { Button } from '@/shared/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from '@/shared/components/ui/dropdown-menu'
import type { Quality } from './keep-playing'

export type Choice = 'auto' | Quality

const label = (choice: Choice) =>
  choice === 'auto' ? '自动' : choice === 'original' ? '原画' : `${choice}p`

interface Props {
  choice: Choice
  playing: Quality
  /** Lower qualities on offer. */
  qualities: number[]
  onChange: (choice: Choice) => void
}

/** Shows what plays, and lets the viewer choose. */
export function QualityMenu({ choice, playing, qualities, onChange }: Props) {
  const state =
    choice === 'auto'
      ? `自动（${label(playing)}）`
      : choice === playing
        ? label(playing)
        : `正在切换到${label(choice)}…`
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label={`清晰度：${state}`}
        render={<Button variant="secondary" />}
      >
        {state}
        <ChevronDownIcon />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="center">
        <DropdownMenuRadioGroup value={choice} onValueChange={onChange}>
          {(['auto', 'original', ...qualities] as const).map((offered) => (
            <DropdownMenuRadioItem
              key={offered}
              value={offered}
              closeOnClick
              className="pointer-coarse:py-2.5"
            >
              {label(offered)}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
