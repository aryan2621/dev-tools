export default function Skeleton({ count, className }: { count: number; className: string }): React.JSX.Element {
  return (
    <ul className={`${className} skeleton`} aria-busy="true" aria-label="Loading">
      {Array.from({ length: count }, (_, i) => (
        <li key={i} className="row">
          <div className="sk" style={{ width: '40%' }} />
          <div className="sk" style={{ width: '75%' }} />
          <div className="sk" style={{ width: '90%' }} />
        </li>
      ))}
    </ul>
  )
}
