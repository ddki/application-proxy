import { Pencil, Trash2 } from "lucide-react"
import { Button } from "@/components/ui/button"

export function RowActions({ label, busy, onEdit, onDelete }: {
  label: string
  busy: boolean
  onEdit: () => void
  onDelete: () => void
}) {
  return <div className="flex gap-1 text-muted-foreground">
    <Button variant="ghost" size="icon" className="hover:bg-primary/8 hover:text-primary"
      disabled={busy} aria-label={"编辑" + label} title="编辑" onClick={onEdit}><Pencil /></Button>
    <Button variant="ghost" size="icon" className="hover:bg-destructive/8 hover:text-destructive"
      disabled={busy} aria-label={"删除" + label} title="删除" onClick={onDelete}><Trash2 /></Button>
  </div>
}
