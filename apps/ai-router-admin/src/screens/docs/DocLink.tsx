import { docHref } from './docIndex'

/**
 * A link to the specification of a kind of backend, for the other screens (the dashboard, the backends) to put beside a
 * kind: `<DocLink service="openai" />` opens the docs tab on that kind's page. Children are the link's text.
 * A kind with no page of its own shows the docs tab's "no such page" note.
 */
const DocLink: React.FC<{ service: string; className?: string; children: React.ReactNode }> = ({ service, className, children }) => (
  <a href={docHref(service)} className={className}>{children}</a>
)

export default DocLink
