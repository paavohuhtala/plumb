// The documentation's front page: every reference, each a card.
import { LocationBar } from "../../ui/LocationBar";
import { Places } from "../../ui/Places";
import { DOCS } from "./docs";
import styles from "./DocsPage.module.css";

export function DocsPage() {
  return (
    <div className={styles.view}>
      <LocationBar crumbs={[{ name: "Documentation" }]} />
      <div className={styles.page}>
        <h2>Documentation</h2>
        <Places places={DOCS} />
      </div>
    </div>
  );
}
