package forge.app;

/** Plain Java tests run on the computer: keep the thinking in classes like Note, away from screens. */
public class NoteTest {
    public static void main(String[] args) {
        assert new Note(1, "Milk", "", 0).heading().equals("Milk");
        assert new Note(1, " ", "\nBuy bread\nand eggs", 0).heading().equals("Buy bread");
        assert new Note(1, "", "x".repeat(60), 0).heading().length() == 41;
    }
}
