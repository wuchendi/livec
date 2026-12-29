import { MonitorIcon, MoonIcon, SunIcon } from 'lucide-react'
import { IconButton } from '@/shared/components/shell/layout/icon-button'
import type { Theme } from './theme-provider'
import { useTheme } from './theme-provider'

const THEMES: { name: Theme; label: string; icon: typeof SunIcon }[] = [
  { name: 'system', label: '跟随系统', icon: MonitorIcon },
  { name: 'light', label: '浅色', icon: SunIcon },
  { name: 'dark', label: '深色', icon: MoonIcon },
]

export function ModeToggle() {
  const { theme, setTheme } = useTheme()
  const index = THEMES.findIndex(({ name }) => name === theme)
  const { label, icon } = THEMES[index]!
  return (
    <IconButton
      label={`外观：${label}`}
      icon={icon}
      side="right"
      onClick={() => setTheme(THEMES[(index + 1) % THEMES.length]!.name)}
    />
  )
}
