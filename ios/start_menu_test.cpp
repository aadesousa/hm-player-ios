// Tests start_menu.h with readings as a display-link tick would take them.  c++ -std=c++20 start_menu_test.cpp && ./a.out
#include "start_menu.h"

#include <cstdio>
#include <cstdlib>

using namespace start_menu;

static int g_failed = 0, g_checked = 0;
#define CHECK(x) \
    do { g_checked++; if (!(x)) g_failed++, std::printf("FAILED line %d: %s\n", __LINE__, #x); } while (0)

static Raw Up() { Raw r; r.up = true; return r; }
static Raw Down() { Raw r; r.down = true; return r; }
static Raw Left() { Raw r; r.left = true; return r; }
static Raw Right() { Raw r; r.right = true; return r; }
static Raw A() { Raw r; r.a = true; return r; }
static Raw Stick(float x, float y) { Raw r; r.stick_x = x, r.stick_y = y; return r; }
static Raw Axes(float x, float y) { Raw r; r.dpad_x = x, r.dpad_y = y; return r; }

int main() {
    const Raw none;
    {   // All four directions of the d-pad's buttons, four rows.
        Menu m;
        CHECK(m.poll(none, 4).selected == 0);
        Result r = m.poll(Down(), 4);
        CHECK(r.moved && r.selected == 1);
        for (int k = 0; k < 120; k++) CHECK(!m.poll(Down(), 4).moved);  // held for two seconds: one step
        m.poll(none, 4);
        CHECK(m.poll(Down(), 4).selected == 2);
        m.poll(none, 4);
        CHECK(m.poll(Down(), 4).selected == 3);
        m.poll(none, 4);
        r = m.poll(Down(), 4);
        CHECK(!r.moved && r.selected == 3);                              // the last row
        m.poll(none, 4);
        CHECK(m.poll(Up(), 4).selected == 2);
        m.poll(none, 4);
        r = m.poll(Left(), 4);
        CHECK(r.side == 2 && !r.moved && !r.main && r.chosen == -1);
        m.poll(none, 4);
        r = m.poll(Right(), 4);
        CHECK(r.side == 2);
        for (int k = 0; k < 60; k++) CHECK(m.poll(Right(), 4).side == -1);
    }
    {   // A press seen in one reading only, and one direction straight after another with no rest between (as when
        // the system's change calls are lost: the readings still differ).
        Menu m;
        m.poll(none, 3);
        CHECK(m.poll(Down(), 3).selected == 1);
        CHECK(m.poll(Up(), 3).selected == 0);
        CHECK(m.poll(Down(), 3).selected == 1);
        CHECK(m.poll(Down(), 3).selected == 1);
        CHECK(m.poll(none, 3).selected == 1);
    }
    {   // The d-pad's axes alone (its buttons say nothing), up positive.
        Menu m;
        m.poll(none, 3);
        CHECK(m.poll(Axes(0, -1), 3).selected == 1);
        CHECK(!m.poll(Axes(0, -1), 3).moved);
        m.poll(none, 3);
        CHECK(m.poll(Axes(0, -1), 3).selected == 2);
        m.poll(none, 3);
        CHECK(m.poll(Axes(0, 1), 3).selected == 1);
        m.poll(none, 3);
        CHECK(m.poll(Axes(-1, 0), 3).side == 1);
        m.poll(none, 3);
        CHECK(m.poll(Axes(1, 0), 3).side == 1);
        m.poll(none, 3);
        CHECK(!m.poll(Axes(0, -0.4f), 3).moved);                         // not half way
        // Buttons and axes both, as most controllers report: still one step.
        Raw both = Down();
        both.dpad_y = -1;
        m.poll(none, 3);
        CHECK(m.poll(both, 3).selected == 2);
        CHECK(!m.poll(both, 3).moved);
    }
    {   // The left stick: one push one step, with a wobble on the way.
        Menu m;
        m.poll(none, 4);
        CHECK(!m.poll(Stick(0, -0.5f), 4).moved);                        // not far enough yet
        CHECK(m.poll(Stick(0, -0.7f), 4).selected == 1);
        CHECK(!m.poll(Stick(0, -1), 4).moved);
        CHECK(!m.poll(Stick(0, -0.5f), 4).moved);                        // still held: above the release point
        CHECK(!m.poll(Stick(0, -0.65f), 4).moved);
        CHECK(!m.poll(Stick(0.5f, -0.5f), 4).moved);                     // swung to the side while held: nothing
        CHECK(!m.poll(Stick(0, -0.2f), 4).moved);                        // let go
        CHECK(m.poll(Stick(0, -0.9f), 4).selected == 2);
        m.poll(none, 4);
        CHECK(m.poll(Stick(0, 0.9f), 4).selected == 1);
        m.poll(none, 4);
        Result r = m.poll(Stick(0.9f, 0.5f), 4);                         // slanted: the longer axis only
        CHECK(r.side == 1 && !r.moved);
        m.poll(none, 4);
        r = m.poll(Stick(-0.9f, -0.5f), 4);
        CHECK(r.side == 1 && !r.moved);
        m.poll(none, 4);
        CHECK(!m.poll(Stick(0.2f, 0.25f), 4).moved);                     // a stick that does not rest at 0
    }
    {   // A, Start and Back.
        Menu m;
        m.poll(none, 4);
        Result r = m.poll(A(), 4);
        CHECK(r.main && r.chosen == -1);
        CHECK(!m.poll(A(), 4).main);                                     // held
        m.poll(none, 4);
        m.poll(Down(), 4);
        m.poll(none, 4);
        r = m.poll(A(), 4);
        CHECK(!r.main && r.chosen == 1);
        m.poll(none, 4);
        Raw s;
        s.start = true;
        CHECK(m.poll(s, 4).main);
        m.poll(none, 4);
        Raw b;
        b.back = true;
        CHECK(m.poll(b, 4).main);
        m.poll(none, 4);
        CHECK(m.poll(Left(), 4).side == 1);
        // On the main button left and right do nothing.
        m.poll(none, 4);
        m.poll(Up(), 4);
        m.poll(none, 4);
        r = m.poll(Right(), 4);
        CHECK(r.side == -1 && !r.main && r.selected == 0);
    }
    {   // What is held at the first reading, or when coming back, is not a press.
        Menu m;
        Result r = m.poll(A(), 4);
        CHECK(!r.main);
        CHECK(!m.poll(A(), 4).main);
        m.poll(none, 4);
        CHECK(m.poll(A(), 4).main);
        m.reset();
        CHECK(!m.poll(Down(), 4).moved);
        m.poll(none, 4);
        CHECK(m.poll(Down(), 4).selected == 1);
    }
    {   // Fewer rows than before (no vibration on this device): the selection stays inside.
        Menu m;
        m.poll(none, 4);
        m.poll(Down(), 4), m.poll(none, 4), m.poll(Down(), 4), m.poll(none, 4), m.poll(Down(), 4), m.poll(none, 4);
        CHECK(m.selected() == 3);
        CHECK(m.poll(none, 2).selected == 1);
        CHECK(!m.poll(Down(), 2).moved);
    }
    {   // dpad(): either source names the direction.
        CHECK(dpad(Up()).up && !dpad(Up()).down);
        CHECK(dpad(Axes(0, 1)).up && dpad(Axes(0, -1)).down && dpad(Axes(-1, 0)).left && dpad(Axes(1, 0)).right);
        CHECK(dpad(none) == Directions{});
    }
    std::printf("%d checks, %d failed\n", g_checked, g_failed);
    return g_failed ? EXIT_FAILURE : EXIT_SUCCESS;
}
