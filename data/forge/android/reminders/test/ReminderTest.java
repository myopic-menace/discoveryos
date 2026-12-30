package forge.app;

import java.time.ZoneId;
import java.time.ZonedDateTime;

public class ReminderTest {
    public static void main(String[] args) {
        ZoneId denver = ZoneId.of("America/Denver");
        ZonedDateTime late = ZonedDateTime.of(2026, 3, 7, 21, 0, 0, 0, denver);
        // The clocks change that night: still eight in the evening.
        assert Reminder.next(late, 20 * 60).toLocalDateTime().toString().equals("2026-03-08T20:00");
        assert Reminder.next(late, 22 * 60).toLocalDateTime().toString().equals("2026-03-07T22:00");
        assert Reminder.next(late, 21 * 60).getDayOfMonth() == 8;
    }
}
