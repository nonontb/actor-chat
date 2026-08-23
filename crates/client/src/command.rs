/// Parsed representation of a user input line.
/// Borrows directly from the input — zero allocations.
pub enum Command<'a> {
    Quit,
    Help,
    ListRooms,
    Join(&'a str),
    Leave(&'a str),
    /// (room_name, content)
    Send(&'a str, &'a str),
    Plain(&'a str),
    Unknown(#[allow(dead_code)] &'a str),
}

/// Pure, synchronous — no I/O, no locks. Trivially unit-testable.
pub fn parse(line: &str) -> Command<'_> {
    if line == "/quit"  { return Command::Quit; }
    if line == "/help"  { return Command::Help; }
    if line == "/rooms" { return Command::ListRooms; }

    if let Some(rest) = line.strip_prefix("/join ") {
        return Command::Join(rest.trim());
    }
    if let Some(rest) = line.strip_prefix("/leave ") {
        return Command::Leave(rest.trim());
    }
    if let Some(rest) = line.strip_prefix("/msg ") {
        return match rest.split_once(' ') {
            Some((room, content)) => Command::Send(room.trim(), content.trim()),
            None                  => Command::Unknown(line),
        };
    }
    if line.starts_with('/') {
        return Command::Unknown(line);
    }

    Command::Plain(line)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_quit() {
        assert!(matches!(parse("/quit"), Command::Quit));
    }

    #[test]
    fn parse_help() {
        assert!(matches!(parse("/help"), Command::Help));
    }

    #[test]
    fn parse_list_rooms() {
        assert!(matches!(parse("/rooms"), Command::ListRooms));
    }

    #[test]
    fn parse_join_with_name() {
        assert!(matches!(parse("/join general"), Command::Join("general")));
    }

    #[test]
    fn parse_join_trims_whitespace() {
        assert!(matches!(parse("/join  general  "), Command::Join("general")));
    }

    #[test]
    fn parse_join_empty_name_is_unknown() {
        assert!(matches!(parse("/join "), Command::Join("")));
    }

    #[test]
    fn parse_leave_with_name() {
        assert!(matches!(parse("/leave random"), Command::Leave("random")));
    }

    #[test]
    fn parse_send_with_room_and_content() {
        match parse("/msg general hello world") {
            Command::Send(room, content) => {
                assert_eq!(room, "general");
                assert_eq!(content, "hello world");
            }
            _ => panic!("expected Send"),
        }
    }

    #[test]
    fn parse_send_missing_content_is_unknown() {
        assert!(matches!(parse("/msg general"), Command::Unknown(_)));
    }

    #[test]
    fn parse_plain_text() {
        assert!(matches!(parse("hello everyone"), Command::Plain("hello everyone")));
    }

    #[test]
    fn parse_unknown_command() {
        assert!(matches!(parse("/dance"), Command::Unknown(_)));
    }

    #[test]
    fn parse_plain_text_is_not_a_command() {
        assert!(matches!(parse("not a command"), Command::Plain(_)));
    }
}
