use caemu::component::{Component, In, InBus, OutBus};
use caemu::delay::Delay;
use caemu::bus::{Bus};
use caemu_macro::comp;

use std::rc::Rc;
use std::cell::RefCell;

#[comp]
pub struct SN74LS00N {
    a: In<1, 4, 10, 13>,
    b: In<2, 5, 9, 12>,
    y: Out<3, 6, 8, 11>,
    gnd: In<7>,
    vcc: In<14>
}

impl Component for SN74LS00N {
    fn eval(&mut self) -> Delay {
        let a = self.a.get_u8();
        let b = self.b.get_u8();
        self.y.set_u8(!(a&b));
        Delay::from_nanos(15)
    }
}

#[comp]
pub struct SN74LS04N {
    a: In<1, 3, 5, 9, 11, 13>,
    y: Out<2, 4, 6, 8, 10, 12>,
    gnd: In<7>,
    vcc: In<14>
}

impl Component for SN74LS04N {
    fn eval(&mut self) -> Delay {
        let a = self.a.get_u8();
        self.y.set_u8(!a);
        Delay::from_nanos(22)
    }
}

#[comp]
pub struct HC138 {
    a: In<1, 2, 3>,
    e: In<4, 5, 6>,
    y: Out<15, 14, 13, 12, 11, 10, 9, 7>,
    gnd: In<8>,
    vcc: In<16>
}

impl Component for HC138 {
    fn eval(&mut self) -> Delay {
        // E1# (pin 4), E2# (pin 5), E3 (pin 6) -> enabled when E1#=0, E2#=0, E3=1 (enable == 4)
        let enable = self.e.get_u8();
        if enable != 4 {
            self.y.set_u8(0xFF);
        } else {
            let a = self.a.get_u8();
            let y = !(1u8 << a);
            self.y.set_u8(y);
        }
        Delay::from_nanos(20)
    }
}


#[cfg(test)]
mod tests {
    use caemu::tester::Tester;
    use caemu::bus::Signal;
    use crate::logics::*;

    #[test]
    fn nand_test() {
        // wrap a nand
        let (mut tester, mut board) = Tester::from(&[1, 2], &[3], SN74LS00N::new(), 14);

        // test few cases
        tester.test(&mut board, vec![Signal::ZERO, Signal::ZERO], vec![Signal::ONE]);
        tester.test(&mut board, vec![Signal::ZERO, Signal::ONE], vec![Signal::ONE]);
        tester.test(&mut board, vec![Signal::ONE, Signal::ZERO], vec![Signal::ONE]);
        tester.test(&mut board, vec![Signal::ONE, Signal::ONE], vec![Signal::ZERO]);
    }

    #[test]
    fn not_test() {
        // wrap a not
        let (mut tester, mut board) = Tester::from(&[1], &[2], SN74LS04N::new(), 14);

        // test few cases
        tester.test(&mut board, vec![Signal::ZERO], vec![Signal::ONE]);
        tester.test(&mut board, vec![Signal::ONE], vec![Signal::ZERO]);
    }

    #[test]
    fn hc138_test() {
        // Inputs: A0(1), A1(2), A2(3), E1#(4), E2#(5), E3(6); Outputs: Y0#(15), Y1#(14), Y2#(13)
        let (mut tester, mut board) =
            Tester::from(&[1, 2, 3, 4, 5, 6], &[15, 14, 13], HC138::new(), 16);

        // Disabled (E3 = 0): all outputs HIGH (ONE)
        tester.test(
            &mut board,
            vec![
                Signal::ZERO,
                Signal::ZERO,
                Signal::ZERO,
                Signal::ZERO,
                Signal::ZERO,
                Signal::ZERO,
            ],
            vec![Signal::ONE, Signal::ONE, Signal::ONE],
        );

        // Enabled (E1#=0, E2#=0, E3=1), A=0 -> Y0#=0, Y1#=1, Y2#=1
        tester.test(
            &mut board,
            vec![
                Signal::ZERO,
                Signal::ZERO,
                Signal::ZERO,
                Signal::ZERO,
                Signal::ZERO,
                Signal::ONE,
            ],
            vec![Signal::ZERO, Signal::ONE, Signal::ONE],
        );

        // Enabled, A=2 -> Y0#=1, Y1#=1, Y2#=0
        tester.test(
            &mut board,
            vec![
                Signal::ZERO,
                Signal::ONE,
                Signal::ZERO,
                Signal::ZERO,
                Signal::ZERO,
                Signal::ONE,
            ],
            vec![Signal::ONE, Signal::ONE, Signal::ZERO],
        );
    }
}
