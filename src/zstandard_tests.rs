#![allow(dead_code)] // Not connected to the HTTP connection yet.

use super::*;

fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn header(bytes: &[u8]) -> Vec<u8> {
    let mut frame = MAGIC.to_le_bytes().to_vec();
    frame.extend_from_slice(bytes);
    frame
}

fn block(frame: &mut Vec<u8>, kind: u32, len: usize, last: bool, payload: &[u8]) {
    let code = (len as u32) << 3 | kind << 1 | u32::from(last);
    frame.extend_from_slice(&code.to_le_bytes()[..3]);
    frame.extend_from_slice(payload);
}

fn compressed(data: &[u8]) -> Vec<u8> {
    let mut frame = header(&[0, 0]);
    block(&mut frame, 2, data.len(), true, data);
    frame
}

fn decode(bytes: &[u8], chunk: usize) -> Result<Vec<u8>> {
    let mut d = Decoder::default();
    let mut output = Vec::new();
    for input in bytes.chunks(chunk) {
        d.push(input, |s| { output.extend_from_slice(s); Ok(()) }, || false)?;
    }
    d.finish()?;
    Ok(output)
}

fn check(bytes: &[u8], output: &[u8]) {
    for chunk in [1, 2, 7, 4096] {
        assert_eq!(decode(bytes, chunk).unwrap(), output);
    }
}

fn sample(n: usize, alphabet: u32) -> Vec<u8> {
    let mut x = 7u32;
    (0..n).map(|_| {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        ((x >> 16) % alphabet) as u8
    }).collect()
}

#[test]
fn compressed_fixtures() {
    check(&hex("28b52ffd0458550100628508853212231029a81fa364f8b21c1be441a1bce4508ff44a5edaad3c8384179119\
        0350010009c0139c686b01"),
        &sample(90, 7));
    check(&hex("28b52ffd0458950300828c1b071068fb88603818a56c8f5d6491840b662d0b45b954af182299fb60a9ee706f\
        fc4b91f49c5f985b7e460a9d8c725d540bc43558824b3f7be0366c68532306af624e65f5600fe4acdd58b498\
        5156e850c2a4c999227f20cedb08a7a23c0239cfba560264d2daea50084900997c0100efd93756"),
        &sample(200, 17));
    check(&hex("28b52ffd0458cd0500f611158211101300130013000a0981c0b69ea2649b00c694877e3cf4442201d80f40d8\
        ee5121058a650d2ff7c6019e539901463cd6a38fdaf89cfbaf05ed924336b2a02b011dc4e8c13bd918ec6d5a\
        39f7e1325d27337128202042631ce403b1984a0ce0cb3d3c4f293840dfae98dc8a637b5aa4148b6a36bf660c\
        128dee9538426bc09e8f630b00220106983db4eb362e8191830d3f2dd8f85410fee6abdd027278de49d1f429\
        588ac920f390f04e60bab836c8c408ca9e1ef206855d"),
        &sample(500, 4));
    check(&hex("28b52ffd0458d53200466528821110260026002600ae603f0061bb478514289635bcdc1b07784e652a240402\
        db7a8a926d0218531efaf1d013890498a4ca07317af04e36067b9b56ce7db84cd7c94c6cc4633dfaa88dcfb9\
        ff5ad02e3964230b06175b45391f07ba2a333fce3a18c59526419b09c10fd10675976d69763864cde6a7e3bc\
        91de07672f789e11ed7101be4750fdfbe262e7c9c6c5ed20453b93e82388f4a057ec90e66b383581058325a8\
        b2a5469282a4a04e6138220820100c0ec833859d1f1240d0b5671b5cb48cc95edc81373d27bce0015b16bfcb\
        0c211d93c478ffc32cdc79e608baee5069f4158069bb3c35090863619975b751c415c8743de00cb3193624ae\
        e4df13b50d3438c209f9a1cbeb2993e0995677c7fbb5014512e4f175f0ecf0e5e4acacc7faea5e5cf87556cd\
        f28104e0eb99f66a51480e9e204afd9368a5f1f336ab1bcbdd6cc246818cdae17e658ec41d3754b276721d97\
        d41bc922b9749b5f5957ce073fc7001be5c1eca942bab25a1bf08a5ee5fc07760416d0ee604c557f80718652\
        934cda10d4dd51e8466591c406abadb6277ea056536670abb1a1bc1661f1d6dcae70b326d1f32cfa030e0bb7\
        87655de6da6acb5798dbef4443bcfd7ba13bac05fac364e8e6fd4125c42f74141b202133fe45c52d03af2fb2\
        26ad9e5c3d62295c3a9e2a324050b7d9e35991be41bd8d0b67b0434cef796c425460121a3a9b7421ed9b70e0\
        d047cb974f0950b0e4e4b6623a4fffee959f2783e7aca48007c97de3ec61f92e680707c67781bc264f32f4f8\
        cea458ecfd04b8e0ac71137e256eca0e58d4492a902589a4854cadd7f182c5109794de2573741c38f0693e34\
        4304a7a2207d7a0b4f8997b680f4e0900be1da3313a5e4b3f66e21e8539ead98a599b67d4b46905c6e0fdd0e\
        891750357db98692530a5350c1f2fdd0ca6522dce2206829cc2f2a83859e8a39d611717b8a9af811970a25c9\
        6ca1491b9b81f69e9890ee790dd0377ca4ace76fcecf5d14c13e10ba793770359fb7b1f003fb8993a81edece\
        8e4348d0ec0a801a476d4e055e5428135a8749d007d3dcac5dacc305a48a387f4a9f3985321bd2a0e6004b4d\
        1581e8490114d2198aacf734e2926888f3327c4d3bac8c50337d735a8e4fc6e1815d3c407982d69b8ee493c8\
        119a0ae176f84aa9f60611b40ef74c948a050fd1cde30753eaed46fe2669c76e394b5d8aa1790cad12b00e12\
        ea57010ec9a86992c2bae5513d5c4d5a584ebe07dc1499da44baefcb8318380324eed3648182a7bdf81d839c\
        1495f99a79dbe1e7bce739f27d986947444f44c22e9f3e48b75116ecc0f45e883b022f046c43aec59c7a97ce\
        ad680c0c50869b755cefcd05f24a2efe25debb82d2f6bff29cc6f6e16e1ca12247db44edd4930006cc012147\
        a73392a10931605283ec842dccef18fdd902396ac1474100ea67799f9e4addef2d9e833f418b45520ccb5581\
        5437a02b98376aa668b5d92208338e0926db34ccd70f38c3314232cbf6a939f554baacf6c45b03716ea95245\
        7255d248e706d131d7c7fbf082ec0693a2f0cb668c19d9c7b669c41d493f5251d09adba670a245346425dda4\
        6fc17c7a6d006758069d5e1efa728ce82cd7206499aef40ef6ea951aeaf54e17b593df54de70f569820833da\
        f24887ba2eab58303fe8e96638748459dbb3308ac19d6b747c9f3360e310cb90bb875e56adbc149724a1b404\
        5e3529968c9579e572782828764a6558f69ddc251807272d4b49e1e7d832636ed22b60e115588d0af13fb5b1\
        5b9e01193806cf7939428dc06b06d975d8043cf010c8bab398bc56ccaf2938c7d50a868ae1885ea77ba77707\
        32a3248076786318e1ae81e0e40aedfe66ce463fd20450694fd8635cf9746aad33235c9d58118301b51a054e\
        0c7411590319fb025a2ce93c16b07bd724808d0911d8aaf077aba51498060b2835581e41d8fe5b33e5c792ce\
        b26bf8c2f849bd56e0417acee9c04310ca4d46ef61d45bd245b2ec23e3c6d286a47b4a51bae16ccf29eb8e25\
        6b4e58badd74d2f9f6c3c7cec478e270225900dddd9bd4fd79c8b9184b9f6505638c107b6ffd8b65a0ba7ce8\
        efd4d2dd20f400b1123a3bdc5dfb274e48408e49a8a20a20a891b9a2610617b072ae4ea5863cbd4254809fd4\
        212e916abf3591b2ee235476142bfce5133b9e5070959e15212b17d8270552a8c147196a934aac3519f6a262\
        250008f8c7ecddae49c7524847065e280c7a3a8765be391576c7c75d2a0acf9496227820d31530c3180885c2\
        21593e047130ad0fb65841"),
        &sample(5000, 4));
    check(&hex("28b52ffd045855000018616263010026aa6e082bac9d8f"),
        &b"abc".repeat(100));
}

#[test]
fn raw_runs_and_skips() {
    let mut data = header(&[0x30, 9]);
    block(&mut data, 0, 3, false, b"abc");
    block(&mut data, 1, 6, true, b"!");
    data.extend_from_slice(&hex("5f2a4d1803000000abcdef502a4d1800000000"));
    data.extend_from_slice(&header(&[0, 0]));
    block(&mut data, 0, 2, true, b"ok");
    check(&data, b"abc!!!!!!ok");
    check(&header(&[32, 0, 1, 0, 0]), b"");
    check(&compressed(&[25, b'k', 0]), b"kkk");
    check(&compressed(&[20, 0, b'x', 0]), b"x");
    check(&compressed(&[28, 0, 0, b'x', 0]), b"x");
}

#[test]
fn tables_survive_blocks_only() {
    let mut data = header(&[0, 0]);
    let first = [8, b'x', 1, 0x54, 1, 0, 0, 1];
    let repeat = [8, b'y', 1, 0xfc, 1];
    block(&mut data, 2, first.len(), false, &first);
    block(&mut data, 0, 1, false, b"!");
    block(&mut data, 2, repeat.len(), true, &repeat);
    check(&data, b"xxxx!yyyy");
    data.extend_from_slice(&compressed(&repeat));
    assert_eq!(decode(&data, 1), Err(Error::MissingTable));

    let mut data = header(&[0, 0]);
    let tree = [0x42, 0xc0, 0, 128, 0x10, 0x15, 0];
    let reuse = [0x43, 0x40, 0, 0x1a, 0];
    block(&mut data, 2, tree.len(), false, &tree);
    block(&mut data, 2, reuse.len(), true, &reuse);
    check(&data, &[0, 1, 0, 1, 1, 0, 1, 0]);
    data.extend_from_slice(&compressed(&reuse));
    assert_eq!(decode(&data, 1), Err(Error::MissingTree));
}

#[test]
fn repeat_distances_and_overlap() {
    let mut c = block::Context::default();
    assert_eq!(c.distance(3, true), Err(Error::Offset));
    for (value, empty, expected) in [(1, false, 1), (1, true, 4), (2, true, 8),
        (3, true, 7), (3, false, 4), (2, false, 7), (12, true, 9)] {
        assert_eq!(c.distance(value, empty), Ok(expected));
    }
    let mut data = header(&[0, 0]);
    block(&mut data, 0, 4, false, b"abcd");
    let payload = [0, 1, 0x54, 0, 0, 7, 1];
    block(&mut data, 2, payload.len(), true, &payload);
    check(&data, b"abcdabcdabcdab");
    assert_eq!(decode(&compressed(&payload), 1), Err(Error::Offset));
}

#[test]
fn http_window_boundary() {
    for descriptor in [103, 104] {
        let mut data = header(&[0, descriptor]);
        block(&mut data, 0, 1, true, b"a");
        check(&data, b"a");
    }
    for descriptor in [105, 255] {
        assert_eq!(decode(&header(&[0, descriptor]), 1), Err(Error::Window));
    }
    for size in [MAX_WINDOW as u64, MAX_WINDOW as u64 + 1, u64::MAX] {
        let mut data = header(&[0xe0]);
        data.extend_from_slice(&size.to_le_bytes());
        let mut decoder = Decoder::default();
        let result = decoder.push(&data, |_| Ok(()), || false);
        if size > MAX_WINDOW as u64 {
            assert_eq!(result, Err(Error::Window));
            assert_eq!(decoder.frame.history.capacity(), 0);
        } else {
            result.unwrap();
            assert_eq!(decoder.frame.window, MAX_WINDOW);
        }
    }
    let mut data = header(&[0xa0]);
    data.extend_from_slice(&(MAX_WINDOW as u32 + 1).to_le_bytes());
    assert_eq!(decode(&data, 1), Err(Error::Window));
}

#[test]
fn history_is_not_a_response_limit() {
    for single in [true, false] {
        let mut data = if single { header(&[0xa0]) } else { header(&[0x80, 56]) };
        let size = MAX_WINDOW + usize::from(!single);
        data.extend_from_slice(&(size as u32).to_le_bytes());
        for _ in 0..64 {
            block(&mut data, 1, MAX_BLOCK, false, &[17]);
        }
        block(&mut data, 1, size - MAX_WINDOW, true, &[17]);
        let mut d = Decoder::default();
        let mut delivered = 0;
        d.push(&data, |s| {
            assert!(s.len() <= 4096 && s.iter().all(|&b| b == 17));
            delivered += s.len();
            Ok(())
        }, || false).unwrap();
        d.finish().unwrap();
        assert_eq!(delivered, size);
    }
    let mut data = header(&[0x60, 0, 0]);
    block(&mut data, 1, 256, true, b"a");
    check(&data, &[b'a'; 256]);
}

#[test]
fn checksum_and_late_errors() {
    let mut data = header(&[0x24, 0, 1, 0, 0]);
    data.extend_from_slice(&0x51d8e999u32.to_le_bytes());
    check(&data, b"");
    let mut data = header(&[0x24, 3]);
    block(&mut data, 0, 3, true, b"abc");
    data.extend_from_slice(&0xad770999u32.to_le_bytes());
    check(&data, b"abc");
    for end in 0..data.len() {
        assert_eq!(decode(&data[..end], 1), Err(Error::Truncated));
    }
    data.pop();
    data.push(0);
    let mut d = Decoder::default();
    let mut out = Vec::new();
    assert_eq!(d.push(&data, |s| { out.extend_from_slice(s); Ok(()) }, || false),
        Err(Error::Checksum));
    assert_eq!(out, b"abc");
    assert_eq!(d.finish(), Err(Error::Closed));
    assert_eq!(d.frame.history.capacity(), 0);
    assert_eq!(decode(&hex("502a4d18ffffffff00"), 1), Err(Error::Truncated));
    assert_eq!(decode(&header(&[32, 3, 9, 0, 0, 1]), 1), Err(Error::ContentSize));
    assert_eq!(decode(&header(&[0x80, 0, 0, 0, 0, 0, 9, 0, 0, 1]), 1), Err(Error::ContentSize));
}

#[test]
fn invalid_frames_and_tables() {
    assert_eq!(decode(&[0; 4], 1), Err(Error::Magic));
    assert_eq!(decode(&header(&[8, 0]), 1), Err(Error::Reserved));
    for tag in 1..=3 {
        assert_eq!(decode(&header(&[tag, 0, 1, 0, 0, 0]), 1), Err(Error::Dictionary));
    }
    assert_eq!(decode(&header(&[0, 0, 7, 0, 0]), 1), Err(Error::BlockType));
    for len in [1025, MAX_BLOCK + 1] {
        let mut data = header(&[0, if len == 1025 { 0 } else { 104 }]);
        block(&mut data, 1, len, true, b"x");
        assert_eq!(decode(&data, 1), Err(Error::BlockSize));
    }
    for (payload, expected) in [
        (&[0, 1, 1][..], Error::SequenceMode),
        (&[0, 1, 0x54, 36], Error::SequenceMode),
        (&[0, 1, 0x80, 15], Error::Distribution),
        (&[0, 1, 0x80, 0xf0, 0xff], Error::Distribution),
        (&[0, 1, 0, 0], Error::Bitstream),
        (&[0, 0, 1], Error::SequenceCount),
        (&[0, 255, 255, 255], Error::SequenceCount),
        (&[0x42, 0x80, 0, 128, 0xf0, 0], Error::Huffman),
        (&[0x42, 0x80, 0, 128, 0, 0], Error::Huffman),
        (&[0x42, 0xc0, 0, 128, 0x10, 0x35, 0], Error::Bitstream),
        (&[0x46, 0xc0, 0, 128, 0x10, 1, 0], Error::Truncated),
        (&[0x15, 0x40, 1, 0], Error::BlockSize),
        (&[8, 1, 1, 0x54, 1, 0, 46, 4, 0x10], Error::BlockSize),
    ] {
        assert_eq!(decode(&compressed(payload), 1), Err(expected), "{payload:?}");
    }
}

#[test]
fn streaming_and_stop() {
    let mut bytes = header(&[0, 0]);
    block(&mut bytes, 0, 3, true, b"abc");
    let mut d = Decoder::default();
    let mut out = Vec::new();
    d.push(&bytes[..10], |s| { out.extend_from_slice(s); Ok(()) }, || false).unwrap();
    assert_eq!(out, b"a");
    assert_eq!(d.push(&bytes[10..], |_| Err(Error::Output), || false), Err(Error::Output));
    assert_eq!(d.push(&[], |_| Ok(()), || false), Err(Error::Closed));
    let mut data = header(&[0, 104]);
    block(&mut data, 1, MAX_BLOCK, true, &[0]);
    let received = std::cell::Cell::new(0);
    let mut d = Decoder::default();
    assert_eq!(d.push(&data, |s| {
        received.set(received.get() + s.len());
        Ok(())
    }, || received.get() >= 4096), Err(Error::Stopped));
    assert_eq!(received.get(), 4096);
    assert_eq!(d.frame.history.capacity(), 0);
    check(&bytes, b"abc");
}

#[test]
fn history_wrap_and_frame_reset() {
    let mut data = header(&[0, 0]);
    block(&mut data, 1, 1024, false, b"a");
    block(&mut data, 0, 4, false, b"xyz!");
    let payload = [0, 1, 0x54, 0, 0, 1, 1];
    block(&mut data, 2, payload.len(), true, &payload);
    let mut expected = vec![b'a'; 1024];
    expected.extend_from_slice(b"xyz!xyz!");
    check(&data, &expected);
    data.extend_from_slice(&compressed(&payload));
    assert_eq!(decode(&data, 1), Err(Error::Offset));
    assert_eq!(decode(&header(&[1, 0, 0]), 1), Err(Error::Dictionary));
}

#[test]
fn compressed_boundaries_and_cancellation() {
    let data = compressed(&[8, b'k', 1, 0x54, 1, 0, 0, 1]);
    for n in 0..data.len() {
        assert_eq!(decode(&data[..n], 1), Err(Error::Truncated));
    }
    let mut d = Decoder::default();
    d.push(&data[..9], |_| Ok(()), || false).unwrap();
    let mut polls = 0;
    let result = d.push(&data[9..], |_| Err(Error::Output), || {
        polls += 1;
        polls == 2
    });
    assert_eq!(result, Err(Error::Stopped));
    assert_eq!(d.frame.compressed.capacity(), 0);
    let mut huge = header(&[0xc0, 0]);
    huge.extend_from_slice(&u64::MAX.to_le_bytes());
    let mut d = Decoder::default();
    d.push(&huge, |_| Ok(()), || false).unwrap();
    assert_eq!(d.frame.window, 1024);
    assert_eq!(d.frame.history.capacity(), 0);
    assert_eq!(d.finish(), Err(Error::Truncated));
}
