import { navigate } from "../../route";
import { modName } from "../mods/mods";
import { LinkButton } from "../../ui/LinkButton";

/** The mod package a user object comes from, opening its page in the Mods tab. */
export function ModLink({ path }: { path: string }) {
  return <LinkButton onClick={() => navigate({ view: "package", path })}>{modName(path)}</LinkButton>;
}
