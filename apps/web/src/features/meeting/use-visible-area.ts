import type { CSSProperties } from 'react'
import { useEffect, useState } from 'react'

const read = () => ({
  top: window.visualViewport?.offsetTop ?? 0,
  height: window.visualViewport?.height ?? window.innerHeight,
})

/** The part of the window that an open keyboard does not cover, as CSS variables. */
export function useVisibleArea() {
  const [{ top, height }, setArea] = useState(read)
  useEffect(() => {
    const viewport = window.visualViewport
    if (!viewport) return
    const controller = new AbortController()
    const { signal } = controller
    const update = () => setArea(read())
    viewport.addEventListener('resize', update, { signal })
    viewport.addEventListener('scroll', update, { signal })
    return () => controller.abort()
  }, [])
  return {
    '--visible-top': `${top}px`,
    '--visible-height': `${height}px`,
  } as CSSProperties
}
