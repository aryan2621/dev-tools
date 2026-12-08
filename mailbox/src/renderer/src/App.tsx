import { useCallback, useEffect, useRef, useState } from 'react'
import type { Account, Draft, MessageRow } from '../../shared/mail'
import { api } from './api'
import { errorMessage } from './lib'
import Sidebar from './components/Sidebar'
import MessageList from './components/MessageList'
import Skeleton from './components/Skeleton'
import Reader from './components/Reader'
import Composer from './components/Composer'

type Selected = { accountId: number; threadId: string }
type ComposerState = { initial: Draft; aiThread?: Selected }
type Pending = { id: number; sendAt: number }

export default function App(): React.JSX.Element {
  const [accounts, setAccounts] = useState<Account[]>([])
  const [filter, setFilter] = useState<number | null>(null)
  const [threads, setThreads] = useState<MessageRow[]>([])
  const [screened, setScreened] = useState<MessageRow[]>([])
  const [screenerView, setScreenerView] = useState(false)
  const [loading, setLoading] = useState(true)
  const [query, setQuery] = useState('')
  const [results, setResults] = useState<MessageRow[] | null>(null)
  const [searching, setSearching] = useState(false)
  const [selected, setSelected] = useState<Selected | null>(null)
  const [composer, setComposer] = useState<ComposerState | null>(null)
  const [composerKey, setComposerKey] = useState(0)
  const [pending, setPending] = useState<Pending | null>(null)
  const [now, setNow] = useState(Date.now())
  const [toast, setToast] = useState('')
  const [notice, setNotice] = useState('')
  const searchRef = useRef<HTMLInputElement>(null)

  const fail = useCallback((e: unknown) => setToast(errorMessage(e)), [])

  const load = useCallback(() => {
    api.listAccounts().then(setAccounts).catch(fail)
    Promise.all([api.listThreads(filter), api.syncingAccounts(), api.screenerList(filter)])
      .then(([rows, syncing, unknown]) => {
        setThreads(rows)
        setScreened(unknown)
        setLoading(!rows.length && syncing.some((id) => filter === null || id === filter))
      })
      .catch((e) => {
        setLoading(false)
        fail(e)
      })
  }, [filter, fail])

  useEffect(() => {
    load()
    return api.onMailChanged(load)
  }, [load])

  const loadOlder = (): Promise<void> =>
    api
      .loadOlder(filter)
      .then((n) => {
        if (n === 0) setNotice('No more emails to fetch')
        load()
      })
      .catch(fail)

  useEffect(() => api.onToast(setToast), [])

  useEffect(() => {
    if (!toast) return
    const t = setTimeout(() => setToast(''), 6000)
    return () => clearTimeout(t)
  }, [toast])

  useEffect(() => {
    if (!notice) return
    const t = setTimeout(() => setNotice(''), 4000)
    return () => clearTimeout(t)
  }, [notice])

  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        searchRef.current?.focus()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  useEffect(() => {
    if (!pending) return
    const t = setInterval(() => {
      const n = Date.now()
      setNow(n)
      if (n >= pending.sendAt) setPending(null)
    }, 1000)
    return () => clearInterval(t)
  }, [pending])

  const clearSearch = (): void => {
    setQuery('')
    setResults(null)
  }

  const runSearch = async (): Promise<void> => {
    if (!query.trim()) return clearSearch()
    setSearching(true)
    try {
      setResults(await api.search(query.trim()))
    } catch (e) {
      fail(e)
    } finally {
      setSearching(false)
    }
  }

  const openComposer = (initial: Draft, aiThread?: Selected): void => {
    setComposerKey((k) => k + 1)
    setComposer({ initial, aiThread })
  }

  const compose = (): void =>
    openComposer({ accountId: filter ?? accounts[0].id, to: '', subject: '', text: '' })

  const undo = async (): Promise<void> => {
    if (!pending) return
    try {
      if (!(await api.cancelSend(pending.id))) setToast('Too late, already sent')
    } catch (e) {
      fail(e)
    }
    setPending(null)
  }

  const secs = pending ? Math.max(0, Math.ceil((pending.sendAt - now) / 1000)) : 0
  const scheduled = pending && pending.sendAt - now > 60000

  return (
    <div className="app">
      <Sidebar
        accounts={accounts}
        filter={filter}
        screenerCount={screened.length}
        screenerActive={screenerView}
        onScreener={() => {
          setScreenerView(true)
          setSelected(null)
          clearSearch()
        }}
        onFilter={(id) => {
          setFilter(id)
          setScreenerView(false)
          setSelected(null)
          clearSearch()
        }}
        onCompose={compose}
        onAccountsChanged={load}
        onError={setToast}
      />
      <section className="list-col">
        <div className="search-bar">
          <input
            ref={searchRef}
            value={query}
            placeholder="Search mail (⌘K)"
            onChange={(e) => {
              setQuery(e.target.value)
              if (!e.target.value) setResults(null)
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') runSearch()
              if (e.key === 'Escape') clearSearch()
            }}
          />
        </div>
        {searching || loading ? (
          <Skeleton count={8} className="message-list" />
        ) : (
          <MessageList
            rows={results ?? (screenerView ? screened : threads)}
            selectedThreadId={selected?.threadId ?? null}
            showAccount={filter === null && accounts.length > 1}
            onSelect={(r) =>
              r.labels.includes('\\Draft')
                ? api.draftOpen(r.id).then((d) => openComposer(d)).catch((e) => fail(e))
                : setSelected({ accountId: r.account_id, threadId: r.thread_id })
            }
            onLoadMore={results || screenerView ? undefined : loadOlder}
          />
        )}
      </section>
      <main className="pane">
        {selected ? (
          <Reader
            key={`${selected.accountId}:${selected.threadId}`}
            accountId={selected.accountId}
            threadId={selected.threadId}
            screener={screenerView && !results}
            onReply={(draft, withAi) => openComposer(draft, withAi ? selected : undefined)}
            onClosed={() => setSelected(null)}
            onError={setToast}
          />
        ) : accounts.length ? (
          <div className="empty">Select a conversation</div>
        ) : (
          <div className="empty welcome">
            <h2>Welcome to Mailbox</h2>
            <p>Add a Gmail account with an app password to get started, using Add account in the sidebar.</p>
          </div>
        )}
      </main>
      {composer && (
        <Composer
          key={composerKey}
          accounts={accounts}
          initial={composer.initial}
          aiThread={composer.aiThread}
          onClose={() => setComposer(null)}
          onQueued={(r) => {
            setNow(Date.now())
            setPending(r)
          }}
          onError={setToast}
        />
      )}
      {pending && (
        <div className="undo-bar">
          {scheduled ? `Scheduled for ${new Date(pending.sendAt).toLocaleString()}` : `Sending in ${secs}s`}
          {' · '}
          <button onClick={undo}>{scheduled ? 'Cancel' : 'Undo'}</button>
        </div>
      )}
      {toast && (
        <div className="toast" onClick={() => setToast('')}>
          {toast}
        </div>
      )}
      {notice && (
        <div className="notice" role="status" onClick={() => setNotice('')}>
          {notice}
        </div>
      )}
    </div>
  )
}
