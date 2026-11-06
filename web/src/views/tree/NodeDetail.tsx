// The inspector's section for the selected node, as in mockup 05: what it runs, its opcode and version, where each
// exit goes, its operands as .sasm names them, and its stored bytes. A node an exit goes to is a link that selects it.
import type { GraphNode } from "../../api/GraphNode";
import type { NodeTarget } from "../../api/NodeTarget";
import { hex } from "../../lib/format";
import { selectNodes } from "../../lib/selection";
import { Label } from "../../ui/Label";
import { LinkButton } from "../../ui/LinkButton";
import styles from "../../ui/Inspector.module.css";

/** The 16 operand bytes as two rows of eight. */
const byteRows = (bytes: string) => {
  const pairs = bytes.toUpperCase().match(/../g) ?? [];
  return [pairs.slice(0, 8).join(" "), pairs.slice(8).join(" ")].filter(Boolean);
};

function Target({ to, select }: { to: NodeTarget; select: (node: number) => void }) {
  if (to.node !== null) return <LinkButton onClick={() => select(to.node!)}>n{to.node}</LinkButton>;
  return <>{to.exit ?? "none"}</>;
}

export function NodeDetail({ node, tabId, treeKey }: { node: GraphNode; tabId: string; treeKey: string }) {
  const select = (n: number) => selectNodes(tabId, treeKey, [n]);
  return (
    <section className={styles.section} aria-label={`Node ${node.node}`}>
      <Label as="h2">Node {node.node}</Label>
      <dl className={styles.props}>
        <dt>Runs</dt>
        <dd>{node.runs}</dd>
        <dt>Opcode</dt>
        <dd className={styles.code}>{hex(node.opcode)}</dd>
        <dt>Version</dt>
        <dd>{node.version}</dd>
        <dt>True</dt>
        <dd className={styles.code}>
          <Target to={node.true_target} select={select} />
        </dd>
        <dt>False</dt>
        <dd className={styles.code}>
          <Target to={node.false_target} select={select} />
        </dd>
        {node.operands.map((o) => (
          <div key={o.name} className={styles.contents}>
            <dt>{o.name}</dt>
            <dd className={styles.code}>{o.value}</dd>
          </div>
        ))}
      </dl>
      <div className={`${styles.code} ${styles.bytes}`} aria-label="Operand bytes">
        {byteRows(node.bytes).map((row) => (
          <div key={row}>{row}</div>
        ))}
      </div>
    </section>
  );
}
