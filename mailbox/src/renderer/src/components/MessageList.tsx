import type { MessageRow } from '../../../shared/mail'

type Props = {
  rows: MessageRow[]
  selectedThreadId: string | null
  showAccount: boolean
  onSelect: (row: MessageRow) => void
}

function senderName(from: string): string {
  return from.replace(/<[^>]*>/, '').replace(/"/g, '').trim() || from
}

function formatDate(ms: number): string {
  const d = new Date(ms)
  return d.toDateString() === new Date().toDateString()
    ? d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })
    : d.toLocaleDateString([], { month: 'short', day: 'numeric' })
}

export default function MessageList({ rows, selectedThreadId, showAccount, onSelect }: Props): React.JSX.Element {
  if (!rows.length) return <div className="empty">No messages</div>
  return (
    <ul className="message-list">
      {rows.map((r) => (
        <li
          key={`${r.account_id}:${r.thread_id}`}
          className={`row${r.thread_id === selectedThreadId ? ' selected' : ''}${r.seen === 0 ? ' unread' : ''}`}
          onClick={() => onSelect(r)}
        >
          <div className="row-top">
            <span className="row-from">{senderName(r.from_addr)}</span>
            {(r.cnt ?? 1) > 1 && <span className="row-cnt">{r.cnt}</span>}
            <span className="row-date">{formatDate(r.date)}</span>
          </div>
          <div className="row-subject">{r.subject}</div>
          <div className="row-snippet">
            {r.has_attach === 1 && (
              <span className="row-attach" aria-label="has attachment">
                📎
              </span>
            )}
            {r.snippet}
          </div>
          {showAccount && <div className="row-account">{r.account_email}</div>}
        </li>
      ))}
    </ul>
  )
}
