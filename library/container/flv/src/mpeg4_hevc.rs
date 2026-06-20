use {
    super::{define::h265_nal_type, errors::Mpeg4AvcHevcError},
    byteorder::BigEndian,
    bytes::BytesMut,
    bytesio::{bytes_reader::BytesReader, bytes_writer::BytesWriter},
};

const H265_START_CODE: [u8; 4] = [0x00, 0x00, 0x00, 0x01];

#[allow(dead_code)]
#[derive(Default)]
pub struct Mpeg4Hevc {
    configuration_version: u8, // 1-only
    general_profile_space: u8, // 2bit,[0,3]
    general_tier_flag: u8,     // 1bit,[0,1]
    general_profile_idc: u8,   // 5bit,[0,31]
    general_profile_compatibility_flags: u32,
    general_constraint_indicator_flags: u64,
    general_level_idc: u8,
    min_spatial_segmentation_idc: u16,
    parallelism_type: u8,        // 2bit,[0,3]
    chroma_format: u8,           // 2bit,[0,3]
    bit_depth_luma_minus8: u8,   // 3bit,[0,7]
    bit_depth_chroma_minus8: u8, // 3bit,[0,7]
    avg_frame_rate: u16,
    constant_frame_rate: u8,   // 2bit,[0,3]
    num_temporal_layers: u8,   // 3bit,[0,7]
    temporal_id_nested: u8,    // 1bit,[0,1]
    length_size_minus_one: u8, // 2bit,[0,3]
    pub nalu_length: u8,
    num_of_arrays: u8,
    parameter_sets_annexb_data: BytesWriter,
}

#[derive(Default)]
pub struct Mpeg4HevcProcessor {
    pub mpeg4_hevc: Mpeg4Hevc,
}

impl Mpeg4HevcProcessor {
    pub fn new() -> Self {
        Self {
            mpeg4_hevc: Mpeg4Hevc::default(),
        }
    }

    fn clear_parameter_sets(&mut self) {
        self.mpeg4_hevc.parameter_sets_annexb_data.clear();
    }

    pub fn decoder_configuration_record_load(
        &mut self,
        bytes_reader: &mut BytesReader,
    ) -> Result<&mut Self, Mpeg4AvcHevcError> {
        self.mpeg4_hevc.configuration_version = bytes_reader.read_u8()?;
        let byte_1 = bytes_reader.read_u8()?;
        self.mpeg4_hevc.general_profile_space = (byte_1 >> 6) & 0x03;
        self.mpeg4_hevc.general_tier_flag = (byte_1 >> 5) & 0x01;
        self.mpeg4_hevc.general_profile_idc = byte_1 & 0x1F;
        self.mpeg4_hevc.general_profile_compatibility_flags =
            bytes_reader.read_u32::<BigEndian>()?;
        self.mpeg4_hevc.general_constraint_indicator_flags =
            bytes_reader.read_u48::<BigEndian>()?;
        self.mpeg4_hevc.general_level_idc = bytes_reader.read_u8()?;
        self.mpeg4_hevc.min_spatial_segmentation_idc =
            bytes_reader.read_u16::<BigEndian>()? & 0x0FFF;
        self.mpeg4_hevc.parallelism_type = bytes_reader.read_u8()? & 0x03;
        self.mpeg4_hevc.chroma_format = bytes_reader.read_u8()? & 0x03;
        self.mpeg4_hevc.bit_depth_luma_minus8 = bytes_reader.read_u8()? & 0x07;
        self.mpeg4_hevc.bit_depth_chroma_minus8 = bytes_reader.read_u8()? & 0x07;
        self.mpeg4_hevc.avg_frame_rate = bytes_reader.read_u16::<BigEndian>()?;

        let byte_23 = bytes_reader.read_u8()?;
        self.mpeg4_hevc.constant_frame_rate = (byte_23 >> 6) & 0x03;
        self.mpeg4_hevc.num_temporal_layers = (byte_23 >> 3) & 0x07;
        self.mpeg4_hevc.temporal_id_nested = (byte_23 >> 2) & 0x01;
        self.mpeg4_hevc.length_size_minus_one = byte_23 & 0x03;
        self.mpeg4_hevc.nalu_length = self.mpeg4_hevc.length_size_minus_one + 1;

        self.mpeg4_hevc.num_of_arrays = bytes_reader.read_u8()?;
        if self.mpeg4_hevc.num_of_arrays > 0 {
            self.clear_parameter_sets();
        }

        for _ in 0..self.mpeg4_hevc.num_of_arrays {
            let array_header = bytes_reader.read_u8()?;
            let nal_unit_type = array_header & 0x3f;
            let num_nalus = bytes_reader.read_u16::<BigEndian>()?;

            for _ in 0..num_nalus {
                let nal_unit_length = bytes_reader.read_u16::<BigEndian>()?;
                let nal_unit = bytes_reader.read_bytes(nal_unit_length as usize)?;

                if h265_nal_type::is_parameter_set(nal_unit_type) {
                    self.mpeg4_hevc
                        .parameter_sets_annexb_data
                        .write(&H265_START_CODE)?;
                    self.mpeg4_hevc
                        .parameter_sets_annexb_data
                        .write(&nal_unit)?;
                }
            }
        }

        Ok(self)
    }

    pub fn h265_mp4toannexb(
        &mut self,
        bytes_reader: &mut BytesReader,
    ) -> Result<BytesMut, Mpeg4AvcHevcError> {
        let mut bytes_writer = BytesWriter::new();
        let mut has_parameter_sets = false;

        while !bytes_reader.is_empty() {
            let size = self.read_nalu_size(bytes_reader)?;
            if size == 0 {
                continue;
            }

            let nalu = bytes_reader.read_bytes(size as usize)?;
            if nalu.is_empty() {
                continue;
            }

            let nalu_type = (nalu[0] >> 1) & 0x3f;
            if h265_nal_type::is_parameter_set(nalu_type) {
                has_parameter_sets = true;
            }

            if h265_nal_type::is_irap(nalu_type)
                && !has_parameter_sets
                && !self.mpeg4_hevc.parameter_sets_annexb_data.is_empty()
            {
                bytes_writer.write(
                    &self
                        .mpeg4_hevc
                        .parameter_sets_annexb_data
                        .get_current_bytes()[..],
                )?;
                has_parameter_sets = true;
            }

            bytes_writer.write(&H265_START_CODE)?;
            bytes_writer.write(&nalu)?;
        }

        Ok(bytes_writer.extract_current_bytes())
    }

    pub fn read_nalu_size(
        &mut self,
        bytes_reader: &mut BytesReader,
    ) -> Result<u32, Mpeg4AvcHevcError> {
        let mut size: u32 = 0;

        for _ in 0..self.mpeg4_hevc.nalu_length {
            size = bytes_reader.read_u8()? as u32 + (size << 8);
        }
        Ok(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_hevc_decoder_config_and_idr_to_annexb() {
        let mut config = BytesMut::from(
            &[
                0x01, 0x01, // configurationVersion, profile
                0x00, 0x00, 0x00, 0x00, // compatibility flags
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // constraint flags
                0x1e, // level
                0xf0, 0x00, // min_spatial_segmentation_idc
                0xfc, // parallelism_type
                0xfc, // chroma_format
                0xf8, // bit_depth_luma_minus8
                0xf8, // bit_depth_chroma_minus8
                0x00, 0x00, // avg_frame_rate
                0x0f, // lengthSizeMinusOne == 3
                0x03, // numOfArrays
                0xa0, 0x00, 0x01, 0x00, 0x02, 0x40, 0x01, // VPS
                0xa1, 0x00, 0x01, 0x00, 0x02, 0x42, 0x01, // SPS
                0xa2, 0x00, 0x01, 0x00, 0x02, 0x44, 0x01, // PPS
            ][..],
        );
        let mut processor = Mpeg4HevcProcessor::new();
        processor
            .decoder_configuration_record_load(&mut BytesReader::new(config.split()))
            .unwrap();

        let mut payload = BytesReader::new(BytesMut::from(
            &[0x00, 0x00, 0x00, 0x03, 0x26, 0x01, 0xab][..],
        ));
        let output = processor.h265_mp4toannexb(&mut payload).unwrap();

        assert_eq!(
            &output[..],
            &[
                0x00, 0x00, 0x00, 0x01, 0x40, 0x01, 0x00, 0x00, 0x00, 0x01, 0x42, 0x01, 0x00, 0x00,
                0x00, 0x01, 0x44, 0x01, 0x00, 0x00, 0x00, 0x01, 0x26, 0x01, 0xab,
            ][..],
        );
    }
}
