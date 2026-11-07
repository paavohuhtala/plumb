// A resource type's name, as the API gives it (BHAV, GMDC, STR#), that says in plain words what it is on hover: "3D
// mesh", "Lighting script". A type the daemon has no summary for reads as plain text. Every name shares one popup,
// mounted once in the shell; the summary is also the name's description for assistive technology.
import { Tooltip } from "@base-ui/react/tooltip";
import { bareKey } from "../lib/keys";
import { useTypeSummary } from "../lib/queries";
import styles from "./TypeName.module.css";

const tip = Tooltip.createHandle<string>();

export function TypeName({ name }: { name: string }) {
  const summary = useTypeSummary(name);
  if (!summary) return <>{name}</>;
  return (
    <Tooltip.Trigger
      handle={tip}
      payload={summary}
      delay={400}
      render={<span className={styles.name} aria-description={summary} />}
    >
      {name}
    </Tooltip.Trigger>
  );
}

/** A key as `TYPE/GROUP/INSTANCE`, its type a hoverable name. */
export function KeyId({ id }: { id: string }) {
  const bare = bareKey(id);
  const at = bare.indexOf("/");
  if (at < 0) return <>{bare}</>;
  return (
    <>
      <TypeName name={bare.slice(0, at)} />
      {bare.slice(at)}
    </>
  );
}

/** The popup the type names share. */
export function TypeTooltip() {
  return (
    <Tooltip.Root handle={tip}>
      {({ payload }) => (
        <Tooltip.Portal>
          <Tooltip.Positioner side="top" sideOffset={6} className={styles.positioner}>
            <Tooltip.Popup className={styles.tip}>{payload}</Tooltip.Popup>
          </Tooltip.Positioner>
        </Tooltip.Portal>
      )}
    </Tooltip.Root>
  );
}
