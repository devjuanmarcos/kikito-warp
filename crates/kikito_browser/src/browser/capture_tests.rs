use super::*;

#[test]
fn tall_pages_are_cut_before_the_image_is_allocated() {
    assert_eq!(capture_height(3000., 1000., (1920, 1000)), 3000.);
    let height = capture_height(1e12, 1000., (1920, 1000));
    let limit = MAX_STITCHED_PIXELS + 1.;
    assert!(height * 1920. <= limit);
    let dense = capture_height(1e12, 1000., (5760, 3000));
    assert!(dense * 3. * 5760. <= limit);
    assert_eq!(capture_height(1e12, 100., (100, 100)), 100. * MAX_CAPTURES);
    assert_eq!(capture_height(1e12, 1000., (100_000, 1000)), 1000.);
}

#[test]
fn an_element_is_cropped_to_the_view() {
    let view = (1000., 700.);
    assert_eq!(
        crop_area(&(10., 20., 100., 50.), view, 2.),
        Some((20, 40, 200, 100))
    );
    assert_eq!(
        crop_area(&(-10., 600., 100., 500.), view, 1.),
        Some((0, 600, 90, 100))
    );
    assert_eq!(crop_area(&(1200., 0., 10., 10.), view, 1.), None);
}

#[test]
fn the_simulated_screen_has_defaults_and_limits() {
    assert_eq!(simulated_screen(&json!({})), Ok(None));
    assert_eq!(
        simulated_screen(&json!({ "mobile": true })),
        Ok(Some((390, 844, true)))
    );
    assert_eq!(
        simulated_screen(&json!({ "width": 768 })),
        Ok(Some((768, 800, false)))
    );
    assert!(simulated_screen(&json!({ "width": 9 })).is_err());
}

#[test]
fn each_width_is_its_own_screen() {
    assert_eq!(
        screens(&json!({ "widths": [390, 1280] })),
        Ok(vec![Some((390, 844, true)), Some((1280, 800, false))])
    );
    assert_eq!(screens(&json!({})), Ok(vec![None]));
    assert!(screens(&json!({ "widths": [] })).is_err());
    assert!(screens(&json!({ "widths": [10] })).is_err());
}
