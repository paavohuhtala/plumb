//! The message the game's error dialog shows for each VM error code. The same table is in
//! `docs/research/vm-errors.md`, which says how the codes were found; a test keeps them equal.

/// Every code with a message, ascending; the message is the game's, spelling included.
const MESSAGES: [(u16, &str); 168] = [
    (0, "No Error"),
    (1, "Bad operator."),
    (2, "Temporary reference out of range."),
    (3, "Bad parameter to update primitive."),
    (4, "Random number range evaluated to zero."),
    (5, "Primitive not supported for this type of object."),
    (6, "Attribute number out of range."),
    (7, "Data number out of range."),
    (8, "Stack number out of range."),
    (9, "Illegal owner field in data reference."),
    (10, "Reference to tree tree parameter when no parameter exists."),
    (11, "Gosub??"),
    (12, "Reference to target object when none exists."),
    (13, "Flag reference is out of range."),
    (14, "Undefined transition found."),
    (15, "Reference to stack object out of range."),
    (16, "Bad alert tree number."),
    (17, "Bad gosub tree number."),
    (18, "Zero distance in finding direction."),
    (19, "Expression attempting to write in a read-only area."),
    (20, "Data value out of range."),
    (21, "No stack object present when required."),
    (22, "Reference to tree table entry that does not exist."),
    (23, "Could not find object reference."),
    (24, "Standard number for a weight assignment is out of range."),
    (25, "Weight number for a weight assignment is out of range."),
    (26, "Motive number out of range or not an acceptable value."),
    (27, "Slot number out of range."),
    (28, "Object referred to must be a person."),
    (29, "Balloon Type Is Invalid. Values are 0:thought, 1:scream, 2:speak."),
    (
        30,
        "Search type is invalid. Types are 0: all motive, 1:mental motives, 2:physical motives.",
    ),
    (31, "Tree table not found"),
    (32, "Bad target slot specified in routing slot."),
    (33, "Person data field is out of range."),
    (34, "Show hide parameter is out of expected range."),
    (35, "Index into object definition out of range."),
    (36, "Invalid snapping mode specified"),
    (37, "Invalid routing slot specified"),
    (38, "Divide by zero."),
    (39, "Bad parameter in look towards primitive."),
    (40, "Bad room id specified"),
    (41, "Bad room value requested."),
    (42, "Invalid global sim call."),
    (43, "Named tree does not exist."),
    (44, "Bad parameter to call named tree."),
    (45, "Unrecognized priority value."),
    (46, "Invalid constant."),
    (47, "Invalid suit location."),
    (48, "Invalid suit index."),
    (49, "Invalid dynamic sprite index"),
    (50, "Invalid object id."),
    (51, "Local out of range."),
    (52, "Stack object for routing either does not exist or is out of world."),
    (53, "Invalid action in tutorial primitive."),
    (54, "More than one passing value specified."),
    (55, "Missing neighbor for data access."),
    (56, "Bad expense type specified."),
    (57, "Career id not found."),
    (58, "Job data not found."),
    (59, "Invalid skin color."),
    (60, "Neighborhood data index out of range."),
    (61, "Start object required."),
    (62, "Tree break encountered."),
    (65, "3D object is not animatable."),
    (66, "3D object is not a person."),
    (67, "Animation name is empty string."),
    (68, "IsGlobal flag not implemented yet."),
    (69, "Material Change on Non 3D object."),
    (70, "Missing Material / Mesh Group Name."),
    (
        71,
        "Animation Primitive called on non Animating object - look at 3DObjectID in obj def.",
    ),
    (72, "Change graphic expression called on non 3D object"),
    (73, "Event Tree handler called on deleted object or invalid object ID"),
    (
        74,
        "Trying to use a Global Animation on a non Edith Person object. Naughty naughty!",
    ),
    (75, "Trying to look_at a non 3D object"),
    (76, "Trying to change a light on a non 3d Object"),
    (77, "Missing Light Name"),
    (78, "Requesting to play an animation on an object for the third time"),
    (79, "Missing Effect Name"),
    (80, "Trying to change an effect on a non 3d Object"),
    (81, "Turn rate must be positive"),
    (
        82,
        "Trying to change an effect on an object with too many Particle Emitters",
    ),
    (83, "Missing requested bone for slot"),
    (
        84,
        "No bone on model corresponding to name in routing slot on destination object",
    ),
    (85, "Can't place in world for some reason"),
    (86, "Temporary token field out of range."),
    (87, "Inventory doesn't exist for ID passed to Manage Inventory."),
    (88, "Index passed to Manage Inventory out of bounds."),
    (89, "Bad parameter value set in Manage Inventory Primitive."),
    (
        90,
        "Trying to perform an animation from the Social Interaction list against a non person.",
    ),
    (91, "Hit Break Point Primitive."),
    (92, "Missing table for model bone names."),
    (93, "Missing (or empty) model bone name."),
    (94, "Missing Action String in table."),
    (95, "3D object is not locomotable."),
    (96, "Invalid pop: locomotion stack is empty"),
    (97, "Locomotion stack is too deep: check for imbalanced push/pops"),
    (98, "IK target animation requires other object"),
    (99, "IK target animation requires 3D model on other object"),
    (100, "IK target animation cannot find bone on other object"),
    (101, "IK target animation cannot find bone on self"),
    (102, "Trying to modify variable in const type tree"),
    (
        103,
        "Requesting a look_at operation that is already running on the object",
    ),
    (104, "The relationship matrix requested could not be found."),
    (105, "Cant run Reach/Drop on non Sim object."),
    (106, "No Object for Reach to work on."),
    (108, "Bad Object Array"),
    (109, "Trying to access array element via iterator that does not exist."),
    (110, "Reach animation does not contain event 0."),
    (
        111,
        "Trying to push nested interaction on someone not in an 'allow nested' interaction",
    ),
    (112, "Invalid number of loops"),
    (113, "Missing reach animation."),
    (114, "Missing Job Title / Phone Services Table (table 147) in Object."),
    (115, "Invalid animation type specified in animation string"),
    (116, "Inventory token index out of range."),
    (117, "Inventory token propert index out of range."),
    (118, "Request for babies count out of range."),
    (119, "Temp0 does not point at a Sim ObjectID."),
    (120, "Bad destination for a 32bit write."),
    (121, "Could load the specified memory icon."),
    (122, "You sent me a crappy GUID, please fix it."),
    (123, "Trying to route while out of world."),
    (124, "Not enough local vars."),
    (125, "Bad or empty button or window GUID."),
    (126, "Animation speed cannot be zero"),
    (127, "Couldn't load memory icon"),
    (128, "Trying to route while in an pre route callback."),
    (129, "Trying to route while in an along route callback."),
    (130, "Trying to route while in an post route callback."),
    (131, "Trying to run default effect - not supported anymore."),
    (132, "Invalid Lot ID."),
    (133, "Hit data break point - Value Changed!"),
    (134, "Person is not selectable."),
    (135, "Cinematic scene not found"),
    (136, "Cinematic animation not found"),
    (137, "Required cinematic actor is missing"),
    (138, "Required cinematic actor is invalid"),
    (139, "Required cinematic actor has no 3D model"),
    (140, "Cinematic origin actor (for camera and light rig) is invalid"),
    (141, "Cinematic origin actor (for camera and light rig) has no 3D model"),
    (142, "Cinematic autoCreate actor is not 0"),
    (143, "Trying to animate a cinematic actor that is not animatable"),
    (144, "Trying to create instance of Template Object"),
    (
        145,
        "Last Find Best Action was Not Successful. Quit trying to run gosub.",
    ),
    (146, "Attempt to change light on object that has no model."),
    (147, "Attempting to Save UI Mode to mode it's already saved at."),
    (
        148,
        "Attempting to create object type that's been unlinked (ie is dead, and has had data removed from it's .package file).",
    ),
    (
        149,
        "Attempted too many look_at requests in one simulator turn on this Sim",
    ),
    (150, "Target object out of world."),
    (151, "Unknown cinematic error."),
    (152, "Another cinematic already is active."),
    (153, "Cinematic camera does not have a choreo queue."),
    (154, "Bad family id."),
    (155, "Trying to save a temp token with instance data into inventory."),
    (156, "Trying to save a temp token with instance data into inventory."),
    (157, "Trying to overwrite an inventory token with instance data."),
    (158, "Invalid species."),
    (159, "Bad number of function parameters."),
    (160, "NULL tree table entry."),
    (161, "Trying to save a temp token with instance data into inventory."),
    (1000, "Stack overflow."),
    (1001, "Stack underflow."),
    (1100, "Undefined Transition."),
    (1101, "Too many iterations."),
    (1102, "Behavior not found. Probably a reset() problem."),
    (1103, "Tree not found. Probably a reset() problem."),
    (1104, "Transition to node that does not exist."),
    (1105, "Check tree primitive blocked completion."),
    (1106, "Max stack depth exceeded."),
];

/// The message of VM error `code`, if the game has one.
pub fn message(code: u16) -> Option<&'static str> {
    MESSAGES
        .binary_search_by_key(&code, |&(c, _)| c)
        .ok()
        .map(|i| MESSAGES[i].1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_the_documents() {
        let doc = include_str!("../../../docs/research/vm-errors.md");
        let rows: Vec<(u16, &str)> = doc
            .lines()
            .filter_map(|line| {
                let (code, message) = line.strip_prefix("| ")?.strip_suffix(" |")?.split_once(" | ")?;
                Some((code.parse().ok()?, message))
            })
            .collect();
        assert_eq!(rows, MESSAGES);
    }

    #[test]
    fn codes_are_found_or_not() {
        assert_eq!(message(38), Some("Divide by zero."));
        assert_eq!(message(1106), Some("Max stack depth exceeded."));
        assert_eq!(message(63), None);
        assert_eq!(message(5000), None);
    }
}
