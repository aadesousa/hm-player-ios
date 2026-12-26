// The start screen's controller logic, apart from UIKit so that it can be tested anywhere (start_menu_test.cpp).
//
// It is fed the controller's state as read on every frame, never the system's "something changed" calls: those can
// be lost, and a lost one used to leave a direction dead. A press is a change between two readings.
// A direction comes from the d-pad's four buttons, from the d-pad's two axes or from the left stick, whichever says so.
#pragma once
#include <cmath>
#include <cstdint>

namespace start_menu {

// One reading. Axes are -1..1 with up and right positive, as GameController gives them.
struct Raw {
    bool up = false, down = false, left = false, right = false;  // the d-pad's buttons
    float dpad_x = 0, dpad_y = 0;                                // the d-pad's axes
    float stick_x = 0, stick_y = 0;                              // the left stick
    bool a = false, start = false, back = false;
};

struct Directions {
    bool up = false, down = false, left = false, right = false;
    bool operator==(const Directions&) const = default;
};

// The d-pad alone: a button or its axis past half way.
inline Directions dpad(const Raw& r) {
    return {r.up || r.dpad_y > 0.5f, r.down || r.dpad_y < -0.5f, r.left || r.dpad_x < -0.5f, r.right || r.dpad_x > 0.5f};
}

// What one reading did.
struct Result {
    int selected = 0;      // the row now selected; 0 is the main button
    bool moved = false;    // the selection changed
    bool main = false;     // the main button: A on row 0, or Start or Back anywhere
    int chosen = -1;       // A on this row (never 0)
    int side = -1;         // left or right on this row (never 0): flips a switch
    const char* what = ""; // for the log
};

class Menu {
public:
    // Forgets what was held: the next reading only says what is held now and does nothing. For a new controller and
    // for coming back to the app, so that a button held meanwhile does not count as pressed.
    void reset() { primed_ = false; }
    int selected() const { return selected_; }

    // `rows`: how many rows can be selected now, the main button included.
    Result poll(const Raw& r, int rows) {
        // The stick counts once it is pushed well over and until it is nearly back, and only along its longer axis:
        // one push is one step, and a slanted push is not two.
        const float ax = std::fabs(r.stick_x), ay = std::fabs(r.stick_y);
        const float limit = stick_held_ ? 0.35f : 0.6f;
        Directions stick;
        if (ax > limit || ay > limit) {
            if (ay >= ax) (r.stick_y > 0 ? stick.up : stick.down) = true;
            else (r.stick_x > 0 ? stick.right : stick.left) = true;
        }
        if (stick_held_ && (stick.up || stick.down || stick.left || stick.right)) stick = stick_;  // no turning mid-push
        stick_held_ = stick.up || stick.down || stick.left || stick.right;
        stick_ = stick;
        const Directions pad = dpad(r);
        const Directions now = {pad.up || stick.up, pad.down || stick.down, pad.left || stick.left, pad.right || stick.right};
        const bool main_now = r.start || r.back;

        Result out;
        if (selected_ >= rows) selected_ = rows - 1;
        if (selected_ < 0) selected_ = 0;
        if (primed_) {
            const bool up = now.up && !held_.up, down = now.down && !held_.down;
            const bool side = (now.left && !held_.left) || (now.right && !held_.right);
            const int before = selected_;
            if (down && !up && selected_ < rows - 1) selected_++, out.what = "down";
            if (up && !down && selected_ > 0) selected_--, out.what = "up";
            out.moved = selected_ != before;
            if ((up || down) && !out.moved) out.what = up && down ? "up and down at once" : "at the end";
            if (main_now && !main_held_) {
                out.main = true, out.what = "main button";
            } else if (r.a && !a_held_) {
                if (selected_ == 0) out.main = true, out.what = "main button";
                else out.chosen = selected_, out.what = "chosen";
            } else if (side && selected_ > 0 && !out.moved) {
                out.side = selected_, out.what = "switched";
            }
        } else {
            out.what = "first reading";
        }
        primed_ = true;
        held_ = now, a_held_ = r.a, main_held_ = main_now;
        out.selected = selected_;
        return out;
    }

private:
    int selected_ = 0;
    bool primed_ = false, a_held_ = false, main_held_ = false, stick_held_ = false;
    Directions held_, stick_;
};

}  // namespace start_menu
