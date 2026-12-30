import { Button } from '@/shared/components/ui/button'

/** Asks before a room is shown that should be hidden. The parent offers how to stop. */
export function Consent({ onProceed }: { onProceed: () => void }) {
  return (
    <div role="alert" className="space-y-3 rounded-lg border p-4 text-sm">
      <p>背景没有加载成功。如果继续，别人会看到你的房间。</p>
      <Button onClick={onProceed}>不用特效继续</Button>
    </div>
  )
}
