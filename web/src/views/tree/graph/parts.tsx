// What the flow graph and the call graph draw alike: arrowheads for each kind of edge, and a legend of the kinds.
import styles from "./GraphView.module.css";

/** An arrowhead per edge kind, `${ids}-${kind}`, coloured by the kind's class. */
export function ArrowMarkers({ ids, kinds }: { ids: string; kinds: readonly string[] }) {
  return (
    <defs>
      {kinds.map((k) => (
        <marker
          key={k}
          id={`${ids}-${k}`}
          viewBox="0 0 8 8"
          refX="7.5"
          refY="4"
          markerWidth="7"
          markerHeight="7"
          markerUnits="userSpaceOnUse"
          orient="auto"
        >
          <path className={styles[k]} d="M0,0.6 L8,4 L0,7.4 z" />
        </marker>
      ))}
    </defs>
  );
}

/** The edge kinds, each a swatch of its class and a name. */
export function Legend({ items }: { items: readonly [className: string, name: string][] }) {
  return (
    <div className={styles.legend} aria-hidden="true">
      {items.map(([cls, name]) => (
        <span key={cls}>
          <i className={styles[cls]} />
          {name}
        </span>
      ))}
    </div>
  );
}
